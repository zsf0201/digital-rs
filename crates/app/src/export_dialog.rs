//! GUI export dialog for SVG / PNG / ZIP (FILE-08 / FILE-09 / FILE-11).
//!
//! The dialog collects the export kind, target path and PNG scale, then emits
//! [`ExportDialogEvent::Export`]. [`run_export`] dispatches the request to the
//! shared `digital_cli` export helpers so the GUI and `CLI svg` stay on the
//! same pipeline.

use std::path::{Path, PathBuf};

use digital_cli::SvgOptions;
use digital_formats::CircuitData;
use digital_formats::library::Library;
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    Context, Div, EventEmitter, Focusable, FontWeight, KeyDownEvent, ParentElement, Render,
    SharedString, Subscription, Window, div, prelude::*, px,
};

use crate::skin;
use crate::text_input::{TextInput, TextInputEvent};

/// Dialog width as a fraction of `layout.palette_width`.
const EXPORT_DIALOG_SCALE: f32 = 0.95;

/// Export formats offered by the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind {
    Svg,
    Png,
    Gif,
    Zip,
}

impl ExportKind {
    pub const ALL: [ExportKind; 4] = [
        ExportKind::Svg,
        ExportKind::Png,
        ExportKind::Gif,
        ExportKind::Zip,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            ExportKind::Svg => "svg",
            ExportKind::Png => "png",
            ExportKind::Gif => "gif",
            ExportKind::Zip => "zip",
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            ExportKind::Svg => "export.kind_svg",
            ExportKind::Png => "export.kind_png",
            ExportKind::Gif => "export.kind_gif",
            ExportKind::Zip => "export.kind_zip",
        }
    }

    /// ZIP export needs the on-disk circuit path to collect subcircuits and
    /// referenced files.
    pub fn needs_circuit_path(self) -> bool {
        matches!(self, ExportKind::Zip)
    }
}

/// One export request emitted by [`ExportDialog`].
#[derive(Clone, Debug, PartialEq)]
pub struct ExportRequest {
    pub kind: ExportKind,
    pub path: PathBuf,
    pub scale: f32,
}

/// Events emitted by [`ExportDialog`].
#[derive(Clone, Debug, PartialEq)]
pub enum ExportDialogEvent {
    Close,
    Export {
        kind: ExportKind,
        path: PathBuf,
        scale: f32,
    },
}

/// Failure of [`run_export`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportError {
    /// ZIP export was requested without an on-disk circuit path.
    NoCircuitPath,
    /// The underlying exporter returned an error message.
    Failed(String),
}

impl ExportError {
    pub fn message(&self, lang: Language) -> String {
        match self {
            ExportError::NoCircuitPath => t(lang, "export.no_circuit_path").to_owned(),
            ExportError::Failed(detail) => detail.clone(),
        }
    }
}

/// Default output path for `kind` next to `circuit_path` (or `circuit.<ext>`
/// when the circuit has not been saved yet).
pub fn suggested_path(circuit_path: Option<&Path>, kind: ExportKind) -> PathBuf {
    match circuit_path {
        Some(path) => path.with_extension(kind.extension()),
        None => PathBuf::from(format!("circuit.{}", kind.extension())),
    }
}

/// Runs one export request through the shared CLI pipeline.
pub fn run_export(
    request: &ExportRequest,
    data: &CircuitData,
    library: &Library,
    circuit_path: Option<&Path>,
) -> Result<(), ExportError> {
    let opts = SvgOptions::default();
    match request.kind {
        ExportKind::Svg => digital_cli::export_svg_file(data, library, &opts, &request.path)
            .map_err(ExportError::Failed),
        ExportKind::Png => {
            let scale = if request.scale >= 1.5 { 2.0 } else { 1.0 };
            digital_cli::export_png_file(data, library, &opts, scale, &request.path)
                .map_err(ExportError::Failed)
        }
        ExportKind::Gif => {
            let scale = if request.scale >= 1.5 { 2.0 } else { 1.0 };
            digital_cli::export_gif_file(data, library, &opts, scale, &request.path)
                .map_err(ExportError::Failed)
        }
        ExportKind::Zip => match circuit_path {
            Some(path) => digital_cli::export_zip_file(path, library, &request.path)
                .map_err(ExportError::Failed),
            None => Err(ExportError::NoCircuitPath),
        },
    }
}

/// Modal export dialog backed by the shared export helpers.
pub struct ExportDialog {
    lang: Language,
    kind: ExportKind,
    scale: f32,
    circuit_path: Option<PathBuf>,
    path_text: String,
    path_input: gpui::Entity<TextInput>,
    _path_sub: Subscription,
}

impl EventEmitter<ExportDialogEvent> for ExportDialog {}

impl Focusable for ExportDialog {
    fn focus_handle(&self, cx: &gpui::App) -> gpui::FocusHandle {
        self.path_input.read(cx).focus_handle(cx)
    }
}

impl ExportDialog {
    pub fn new(lang: Language, circuit_path: Option<PathBuf>, cx: &mut Context<Self>) -> Self {
        let kind = ExportKind::Svg;
        let path_text = suggested_path(circuit_path.as_deref(), kind)
            .to_string_lossy()
            .into_owned();
        let placeholder = t(lang, "export.path_placeholder");
        let initial = path_text.clone();
        let path_input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            input.set_value(&initial, cx);
            input
        });
        let path_sub = cx.subscribe(
            &path_input,
            |this: &mut Self, _input, event: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(text) = event {
                    this.path_text = text.clone();
                    cx.notify();
                }
            },
        );
        cx.notify();
        Self {
            lang,
            kind,
            scale: 1.0,
            circuit_path,
            path_text,
            path_input,
            _path_sub: path_sub,
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        let placeholder = t(lang, "export.path_placeholder");
        self.path_input
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        cx.notify();
    }

    /// Updates the circuit path used for ZIP export and the default target.
    pub fn set_circuit_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        let old_suggestion = suggested_path(self.circuit_path.as_deref(), self.kind);
        let keep_custom = !self.path_text.trim().is_empty()
            && Path::new(self.path_text.trim()) != old_suggestion.as_path();
        self.circuit_path = path;
        if !keep_custom {
            self.set_path(&suggested_path(self.circuit_path.as_deref(), self.kind), cx);
        }
        cx.notify();
    }

    pub fn kind(&self) -> ExportKind {
        self.kind
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.path_text.trim())
    }

    pub fn circuit_path(&self) -> Option<&Path> {
        self.circuit_path.as_deref()
    }

    pub fn set_kind(&mut self, kind: ExportKind, cx: &mut Context<Self>) {
        if self.kind == kind {
            return;
        }
        let old_suggestion = suggested_path(self.circuit_path.as_deref(), self.kind);
        let keep_custom = !self.path_text.trim().is_empty()
            && Path::new(self.path_text.trim()) != old_suggestion.as_path();
        self.kind = kind;
        if !keep_custom {
            self.set_path(&suggested_path(self.circuit_path.as_deref(), kind), cx);
        }
        cx.notify();
    }

    pub fn set_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        self.scale = if scale >= 1.5 { 2.0 } else { 1.0 };
        cx.notify();
    }

    pub fn set_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        let text = path.to_string_lossy().into_owned();
        self.path_text = text.clone();
        self.path_input
            .update(cx, |input, cx| input.set_value(&text, cx));
        cx.notify();
    }

    /// True when the dialog has enough information to emit an export.
    pub fn can_export(&self) -> bool {
        !self.path_text.trim().is_empty()
            && (!self.kind.needs_circuit_path() || self.circuit_path.is_some())
    }

    /// Builds the request that [`Self::submit`] would emit.
    pub fn request(&self) -> Option<ExportRequest> {
        if !self.can_export() {
            return None;
        }
        Some(ExportRequest {
            kind: self.kind,
            path: self.path(),
            scale: self.scale,
        })
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self.request() {
            cx.emit(ExportDialogEvent::Export {
                kind: request.kind,
                path: request.path,
                scale: request.scale,
            });
        }
    }

    fn browse(&mut self, cx: &mut Context<Self>) {
        let filter_name = t(self.lang, self.kind.label_key()).to_owned();
        let extension = self.kind.extension();
        let mut dialog = rfd::FileDialog::new().add_filter(filter_name, &[extension]);
        if let Some(name) = self.path().file_name().and_then(|name| name.to_str()) {
            dialog = dialog.set_file_name(name);
        }
        if let Some(path) = dialog.save_file() {
            self.set_path(&path, cx);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(ExportDialogEvent::Close);
            }
            "enter" | "return" => {
                cx.stop_propagation();
                self.submit(cx);
            }
            _ => {}
        }
    }

    fn render_kind_row(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let mut row = div().flex().flex_row().gap(px(space::S1));
        for kind in ExportKind::ALL {
            let selected = self.kind == kind;
            let button = widgets::button(
                theme,
                SharedString::from(format!("export-kind-{kind:?}")),
                t(self.lang, kind.label_key()),
                ButtonVariant::Pill,
                ButtonSize::Sm,
                ControlState {
                    disabled: false,
                    selected,
                },
                None,
            )
            .on_click(cx.listener(move |this, _, _window, cx| {
                this.set_kind(kind, cx);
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
                    .child(t(self.lang, "export.kind")),
            )
            .child(row)
    }

    fn render_scale_row(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let mut row = div().flex().flex_row().gap(px(space::S1));
        for (label, scale) in [("1x", 1.0_f32), ("2x", 2.0_f32)] {
            let selected = (self.scale - scale).abs() < f32::EPSILON;
            let button = widgets::button(
                theme,
                SharedString::from(format!("export-scale-{}", if scale > 1.5 { 2 } else { 1 })),
                label,
                ButtonVariant::Pill,
                ButtonSize::Sm,
                ControlState {
                    disabled: false,
                    selected,
                },
                None,
            )
            .on_click(cx.listener(move |this, _, _window, cx| {
                this.set_scale(scale, cx);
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
                    .child(t(self.lang, "export.scale")),
            )
            .child(row)
    }

    fn render_path_row(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let input = div()
            .flex()
            .items_center()
            .flex_1()
            .min_w(px(0.))
            .h(px(theme.layout.control))
            .px(px(space::S2))
            .rounded(px(theme.radii.sm))
            .border_1()
            .border_color(tokens.line_control)
            .bg(tokens.surface)
            .child(self.path_input.clone());
        let browse = widgets::button(
            theme,
            "export-browse",
            t(self.lang, "export.browse"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _, _window, cx| {
            this.browse(cx);
        }));
        div()
            .flex()
            .flex_col()
            .gap(px(space::S1))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "export.path")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(input)
                    .child(browse),
            )
    }
}

impl Render for ExportDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let close = widgets::button(
            &theme,
            "export-close",
            t(self.lang, "dialog.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _, _window, cx| {
            cx.emit(ExportDialogEvent::Close);
        }));

        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(theme.radii.md))
            .child(self.render_kind_row(&theme, cx));
        if matches!(self.kind, ExportKind::Png | ExportKind::Gif) {
            body = body.child(self.render_scale_row(&theme, cx));
        }
        body = body.child(self.render_path_row(&theme, cx));
        if self.kind.needs_circuit_path() && self.circuit_path.is_none() {
            body = body.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.warn)
                    .child(t(self.lang, "export.no_circuit_path")),
            );
        }

        let cancel = widgets::button(
            &theme,
            "export-cancel",
            t(self.lang, "dialog.cancel"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _, _window, cx| {
            cx.emit(ExportDialogEvent::Close);
        }));
        let export = widgets::button(
            &theme,
            "export-submit",
            t(self.lang, "export.export"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState {
                disabled: !self.can_export(),
                selected: false,
            },
            None,
        )
        .on_click(cx.listener(|this, _, _window, cx| {
            this.submit(cx);
        }));

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * EXPORT_DIALOG_SCALE))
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
                                    .child(t(self.lang, "export.title")),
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
                            .child(cancel)
                            .child(export),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_map_to_extensions_and_labels() {
        assert_eq!(ExportKind::Svg.extension(), "svg");
        assert_eq!(ExportKind::Png.extension(), "png");
        assert_eq!(ExportKind::Gif.extension(), "gif");
        assert_eq!(ExportKind::Zip.extension(), "zip");
        assert!(!ExportKind::Svg.needs_circuit_path());
        assert!(!ExportKind::Png.needs_circuit_path());
        assert!(!ExportKind::Gif.needs_circuit_path());
        assert!(ExportKind::Zip.needs_circuit_path());
        let keys: Vec<&str> = ExportKind::ALL
            .iter()
            .map(|kind| kind.label_key())
            .collect();
        assert_eq!(
            keys,
            vec![
                "export.kind_svg",
                "export.kind_png",
                "export.kind_gif",
                "export.kind_zip"
            ]
        );
    }

    #[test]
    fn suggested_path_replaces_extension_or_uses_default_name() {
        let circuit = Path::new("C:/work/FullAdder.dig");
        assert_eq!(
            suggested_path(Some(circuit), ExportKind::Svg),
            PathBuf::from("C:/work/FullAdder.svg")
        );
        assert_eq!(
            suggested_path(Some(circuit), ExportKind::Png),
            PathBuf::from("C:/work/FullAdder.png")
        );
        assert_eq!(
            suggested_path(Some(circuit), ExportKind::Zip),
            PathBuf::from("C:/work/FullAdder.zip")
        );
        assert_eq!(
            suggested_path(None, ExportKind::Svg),
            PathBuf::from("circuit.svg")
        );
        assert_eq!(
            suggested_path(None, ExportKind::Zip),
            PathBuf::from("circuit.zip")
        );
    }

    #[test]
    fn export_error_messages_use_i18n_or_detail() {
        let detail = ExportError::Failed("Error writing file x.svg.".to_owned());
        assert_eq!(detail.message(Language::En), "Error writing file x.svg.");
        let missing = ExportError::NoCircuitPath;
        assert!(!missing.message(Language::En).is_empty());
        assert!(!missing.message(Language::Zh).is_empty());
    }

    #[test]
    fn run_export_dispatches_svg_png_and_zip() {
        let dir = std::env::temp_dir().join(format!("digital_rs_export_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes/>
  <visualElements>
    <visualElement>
      <elementName>In</elementName>
      <elementAttributes>
        <entry><string>Label</string><string>E1</string></entry>
      </elementAttributes>
      <pos x="0" y="0"/>
    </visualElement>
    <visualElement>
      <elementName>Out</elementName>
      <elementAttributes>
        <entry><string>Label</string><string>Q1</string></entry>
      </elementAttributes>
      <pos x="200" y="0"/>
    </visualElement>
  </visualElements>
  <wires>
    <wire><p1 x="40" y="20"/><p2 x="200" y="20"/></wire>
  </wires>
</circuit>"#;
        let circuit_path = dir.join("Sample.dig");
        std::fs::write(&circuit_path, xml).unwrap();
        let dig = digital_formats::DigFile::read(&circuit_path).unwrap();
        let data = dig.circuit();
        let library = Library::empty();

        let svg_path = dir.join("Sample.svg");
        let svg_request = ExportRequest {
            kind: ExportKind::Svg,
            path: svg_path.clone(),
            scale: 1.0,
        };
        run_export(&svg_request, &data, &library, Some(&circuit_path)).unwrap();
        let svg = std::fs::read_to_string(&svg_path).unwrap();
        assert!(svg.contains("<svg"));

        let png_path = dir.join("Sample.png");
        let png_request = ExportRequest {
            kind: ExportKind::Png,
            path: png_path.clone(),
            scale: 2.0,
        };
        run_export(&png_request, &data, &library, Some(&circuit_path)).unwrap();
        let png = std::fs::read(&png_path).unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));

        let zip_path = dir.join("Sample.zip");
        let zip_request = ExportRequest {
            kind: ExportKind::Zip,
            path: zip_path.clone(),
            scale: 1.0,
        };
        assert_eq!(
            run_export(&zip_request, &data, &library, None),
            Err(ExportError::NoCircuitPath)
        );
        run_export(&zip_request, &data, &library, Some(&circuit_path)).unwrap();
        let zip = std::fs::read(&zip_path).unwrap();
        assert!(zip.starts_with(b"PK"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
