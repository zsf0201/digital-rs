//! Main GPUI shell for Digital-RS (M1 schematic editor).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use digital_components::peripherals::PeripheralInput;
use digital_core::attrs::AttrValue;
use digital_formats::CircuitData;
use digital_formats::library::Library;
use digital_rs::analysis_view::{AnalysisKind, AnalysisView, AnalysisViewEvent};
use digital_rs::atf_dialog::{AtfDialog, AtfDialogEvent, AtfExportState};
use digital_rs::attr_view::{AttrView, AttrViewEvent, apply_pairs, fields_for_element};
use digital_rs::audit;
use digital_rs::canvas::{
    CanvasEvent, CanvasTool, ContextAction, PipetteMode, SchematicCanvas, WireMode,
};
use digital_rs::circuit_props::{CircuitPropsDialog, CircuitPropsEvent};
use digital_rs::clipboard;
use digital_rs::commands::{CommandId, FocusContext, MENUS, MenuEntry, shortcut_command};
use digital_rs::data_table_view::{DataTableView, DataTableViewEvent};
use digital_rs::data_view::{DataView, DataViewEvent};
use digital_rs::dialogs::{
    AboutDialog, AboutDialogEvent, CommandPaletteDialog, ErrorDialog, ErrorDialogEvent,
    PaletteDialogEvent, SettingsDialog, SettingsDialogEvent, ShortcutsDialog, ShortcutsDialogEvent,
    TextPromptDialog, TextPromptDialogEvent, toast_box,
};
use digital_rs::document::{ClipboardFragment, SchematicDocument};
use digital_rs::export_dialog::{ExportDialog, ExportDialogEvent, ExportRequest, run_export};
use digital_rs::expr_view::{ExprView, ExprViewEvent};
use digital_rs::favorites::ViewFavorites;
use digital_rs::find_panel::{FindPanel, FindPanelEvent};
use digital_rs::fsm_view::{FsmView, FsmViewEvent};
use digital_rs::generic_dialog::{
    GENERIC_KEY, GenericDialog, GenericDialogEvent, format_generic_args,
};
use digital_rs::graph_view::{GraphView, GraphViewEvent};
use digital_rs::hdl_view::{HdlView, HdlViewEvent};
use digital_rs::help_view::{HelpView, HelpViewEvent};
use digital_rs::item_picker::{ItemPickerDialog, ItemPickerEvent};
use digital_rs::library::{
    Category, DefaultAttr, LibraryCircuit, LibraryDragItem, LibraryDragPreview, default_attributes,
    element_icon, library_dirs_with_extra, localized_element_name, scan_library_dirs,
    search_builtins, search_circuits, short_element_name,
};
use digital_rs::numbering::{self, NumberingOptions, NumberingWizard};
use digital_rs::optimizer_dialog::{OptimizerDialog, OptimizerDialogEvent};
use digital_rs::palette_state::{PaletteAction, build_rows};
use digital_rs::periph_view::{PeriphView, PeriphViewEvent, probe_rows_from_model};
use digital_rs::plugin_view::{PluginView, PluginViewEvent};
use digital_rs::shape_view::{
    CUSTOM_SHAPE_KEY, SHAPE_TYPE_KEY, ShapeEditorView, ShapeEditorViewEvent, shape_type_attr,
};
use digital_rs::simulation::{RunToBreakOutcome, Simulation, level_u8};
use digital_rs::skin::{self, hover_key};
use digital_rs::stats_view::{StatsView, StatsViewEvent};
use digital_rs::test_editor_view::{
    TestCaseDraft, TestEditorView, TestEditorViewEvent, test_case_attributes,
};
use digital_rs::test_runner_view::{
    RestoreInput, TestRunnerView, TestRunnerViewEvent, restore_row_inputs_for_cases,
    restore_row_inputs_for_file,
};
use digital_rs::text_input::{TextInput, TextInputEvent};
use digital_rs::theme_fade::ThemeFade;
use digital_rs::theme_map::palette_from_tokens;
use digital_rs::toast::{Toast, ToastAction, ToastTone, Toasts};
use digital_rs::truth_view::{TruthView, TruthViewEvent};
use digital_rs::tutorial_view::{TutorialView, TutorialViewEvent};
use digital_rs::wave_view::{WaveView, WaveViewEvent};
use digital_scene::{Hit, Schematic};
use digital_ui::config::{self, AppConfig, ThemeChoice, WindowBoundsConfig};
use digital_ui::remote::{RemoteBackend, RemoteConfig, RemoteServer};
use digital_ui::update::{SystemTransport, UpdateChecker, UpdateError, UpdateStatus};
use digital_ui::views::attribute_dialog::{AttributeField, AttributeKind, AttributeValue};
use digital_ui::views::data_editor::{WordSize, word_at, word_count};
use digital_ui::views::tests::{
    self as tests_view, TestCaseRow, TestFilter, TestLabels, TestStatus, TestSummary,
    TestsHandlers, TestsProps,
};
use digital_ui::{
    Language, Theme, ThemeId, WindowBackdrop, format_placeholders, icon, t, theme_spec,
};
use gpui::{
    AnimationExt, App, Bounds, ClickEvent, Context, Div, ElementId, Entity, ExternalPaths,
    FocusHandle, Focusable, FontWeight, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Render, Rgba, SharedString, Stateful, Subscription, TitlebarOptions, Window,
    WindowAppearance, WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowOptions,
    div, point, prelude::*, px, relative, size,
};

const SIM_TICK_MS: u64 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewMode {
    Schematic,
    Waveform,
    Tests,
}

/// What the unsaved-changes confirmation should do once the user decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingClose {
    Window,
    Quit,
}

/// Accordion animation for one library category (expand/collapse).
struct LibToggle {
    index: usize,
    started: Instant,
    opening: bool,
}

const LIB_TOGGLE_MS: f32 = 190.0;

/// Small glass tooltip shown when hovering icon-only toolbar buttons.
struct TooltipLabel {
    text: &'static str,
}

impl Render for TooltipLabel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tk = &theme.tokens;
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(theme.radii.md))
            .bg(tk.raised)
            .border_1()
            .border_color(tk.hover)
            .shadow(skin::shadow_sm(&theme))
            .text_size(px(theme.sizes.xs))
            .text_color(tk.ink)
            .child(self.text)
    }
}

/// Maps a partial-simulation model back to full-circuit indices.
#[derive(Clone, Debug)]
struct SimScope {
    /// Partial element index -> full `circuit.elements` index.
    elements: Vec<usize>,
    /// Partial wire index -> full `circuit.wires` index.
    wires: Vec<usize>,
}

/// What a submitted [`TextPromptDialog`] should apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromptAction {
    AddPrefix,
}

/// Maps a digit key (`"0"`..`"9"`) to its view-bookmark slot.
fn favorite_slot(key: &str) -> Option<usize> {
    let bytes = key.as_bytes();
    if bytes.len() == 1 && bytes[0].is_ascii_digit() {
        Some((bytes[0] - b'0') as usize)
    } else {
        None
    }
}

fn is_dark_window(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Whether the canvas must ignore scroll and key input because an overlay,
/// menu or demo presentation owns the interaction.
fn canvas_input_blocked(overlay_open: bool, menu_open: bool, demo_mode: bool) -> bool {
    overlay_open || menu_open || demo_mode
}

/// UI font with CJK fallbacks: Inter for Latin, Noto Sans SC for Chinese.
pub(crate) fn ui_font(theme: &Theme) -> gpui::Font {
    gpui::Font {
        family: theme.fonts.ui.clone().into(),
        fallbacks: Some(gpui::FontFallbacks::from_fonts(vec![
            "Noto Sans SC".to_string(),
            "Microsoft YaHei UI".to_string(),
            "Segoe UI".to_string(),
        ])),
        ..Default::default()
    }
}

/// Window bounds clamped to the primary display's work area.  GPUI 0.3 reports
/// `visible_bounds()` in logical pixels, the same unit as window geometry.
pub(crate) fn clamped_window_bounds(cx: &App, desired_w: f32, desired_h: f32) -> Bounds<Pixels> {
    let mut w = desired_w;
    let mut h = desired_h;
    let mut origin = None;
    if let Some(display) = cx.primary_display() {
        let visible = display.visible_bounds();
        let avail_w = visible.size.width.as_f32();
        let avail_h = visible.size.height.as_f32();
        let max_w = (avail_w - 32.0).max(1080.0);
        let max_h = (avail_h - 32.0).max(680.0);
        w = w.min(max_w);
        h = h.min(max_h);
        origin = Some(point(
            px(visible.origin.x.as_f32() + ((avail_w - w) * 0.5).max(0.0)),
            px(visible.origin.y.as_f32() + ((avail_h - h) * 0.5).max(0.0)),
        ));
    }
    match origin {
        Some(origin) => Bounds {
            origin,
            size: size(px(w), px(h)),
        },
        None => Bounds::centered(None, size(px(w), px(h)), cx),
    }
}

/// Restores the saved main-window bounds (GUI-06), clamped to the primary
/// display and the minimum window size.
pub(crate) fn restored_window_bounds(
    cx: &App,
    saved: Option<WindowBoundsConfig>,
) -> Bounds<Pixels> {
    let Some(b) = saved.filter(WindowBoundsConfig::is_valid) else {
        return clamped_window_bounds(cx, 1440.0, 900.0);
    };
    let b = b.clamped(1080.0, 680.0);
    let mut origin = point(px(b.x), px(b.y));
    let mut w = b.w;
    let mut h = b.h;
    if let Some(display) = cx.primary_display() {
        let v = display.visible_bounds();
        let vx = v.origin.x.as_f32();
        let vy = v.origin.y.as_f32();
        let vw = v.size.width.as_f32();
        let vh = v.size.height.as_f32();
        w = w.min((vw - 32.0).max(1080.0));
        h = h.min((vh - 32.0).max(680.0));
        let x = b.x.clamp(vx, (vx + vw - w).max(vx));
        let y = b.y.clamp(vy, (vy + vh - h).max(vy));
        origin = point(px(x), px(y));
    }
    Bounds {
        origin,
        size: size(px(w), px(h)),
    }
}

/// Maps known English model errors to localized status-bar text.
fn localize_status_note(lang: Language, note: &str) -> String {
    if note.starts_with("No output connected to a wire") {
        return t(lang, "status.err_no_out").to_owned();
    }
    note.to_owned()
}

/// Elements whose `Data` attribute is edited by the data editor.
fn is_data_editor_element(name: &str) -> bool {
    matches!(
        name,
        "ROM"
            | "ROMDualPort"
            | "EEPROM"
            | "EEPROMDualPort"
            | "RAMDualPort"
            | "RAMSinglePort"
            | "RAMSinglePortSel"
            | "RAMAsync"
            | "BlockRAMDualPort"
            | "RAMDualAccess"
            | "RegisterFile"
            | "LookUpTable"
    )
}

fn doc_title(doc: &SchematicDocument, lang: Language) -> String {
    let base = doc
        .path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| t(lang, "file.untitled").to_string());
    if doc.dirty { format!("{base} *") } else { base }
}

fn fsm_table_to_analysis(tt: &digital_fsm::TruthTable) -> digital_analysis::TruthTable {
    let mut out = digital_analysis::TruthTable::with_vars(tt.vars.clone());
    for r in &tt.results {
        out.add_result(r.name.clone());
    }
    for (ri, r) in tt.results.iter().enumerate() {
        let table = out.get_result_mut(ri);
        for (row, &v) in r.values.iter().enumerate() {
            table.set(row, v);
        }
    }
    out
}

fn data_attr_to_bytes(text: &str) -> (Vec<u8>, WordSize) {
    let mut values: Vec<u32> = Vec::new();
    for tok in text.split(',') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        if let Some((count, val)) = t.split_once('*') {
            if let (Ok(n), Ok(v)) = (
                count.trim().parse::<usize>(),
                u32::from_str_radix(val.trim(), 16),
            ) {
                for _ in 0..n.min(65536) {
                    values.push(v);
                }
            }
        } else if let Ok(v) = u32::from_str_radix(t, 16) {
            values.push(v);
        }
    }
    let max = values.iter().copied().max().unwrap_or(0);
    let word_size = if max <= 0xff {
        WordSize::Bits8
    } else if max <= 0xffff {
        WordSize::Bits16
    } else {
        WordSize::Bits32
    };
    let width = word_size.bytes();
    let mut bytes = Vec::with_capacity(values.len() * width);
    for v in &values {
        for off in 0..width {
            let shift = 8 * (width - 1 - off);
            bytes.push(((v >> shift) & 0xff) as u8);
        }
    }
    (bytes, word_size)
}

fn bytes_to_data_attr(bytes: &[u8], word_size: WordSize) -> String {
    let words = word_count(bytes.len(), word_size);
    let mut out = Vec::with_capacity(words);
    for i in 0..words {
        out.push(format!("{:x}", word_at(bytes, i, word_size)));
    }
    out.join(",")
}

fn test_labels(lang: Language) -> TestLabels {
    TestLabels {
        title: t(lang, "tests.title").to_owned(),
        empty: t(lang, "tests.no_cases").to_owned(),
        run_all: t(lang, "tests.run_all").to_owned(),
        rerun_failed: t(lang, "tests.rerun_failed").to_owned(),
        passed: t(lang, "tests.passed").to_owned(),
        failed: t(lang, "tests.failed").to_owned(),
        skipped: t(lang, "tests.skipped").to_owned(),
        expected: t(lang, "tests.expected").to_owned(),
        actual: t(lang, "tests.actual").to_owned(),
        description: t(lang, "tests.description").to_owned(),
        duration: t(lang, "tests.duration").to_owned(),
        line: t(lang, "tests.line").to_owned(),
        detail: t(lang, "tests.detail").to_owned(),
        status: t(lang, "tests.status").to_owned(),
    }
}

fn build_sim_library(origin: Option<&Path>, extra_lib_dirs: &[PathBuf]) -> Library {
    let mut lib = origin
        .and_then(|p| p.parent())
        .map(Library::scan)
        .unwrap_or_else(Library::empty);

    if let Some(env_lib) = std::env::var_os("DIGITAL_RS_LIB") {
        for dir in std::env::split_paths(&env_lib) {
            if dir.is_dir() {
                lib.merge(Library::scan(&dir));
            }
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let bundled = dir.join("lib");
        if bundled.is_dir() {
            lib.merge(Library::scan(&bundled));
        }
    }
    for dir in extra_lib_dirs {
        if dir.is_dir() {
            lib.merge(Library::scan(dir));
        }
    }
    let ref_lib = PathBuf::from("D:/digital-ref/Digital-v0.31/Digital/lib");
    if ref_lib.is_dir() {
        lib.merge(Library::scan(&ref_lib));
    }
    lib
}

fn build_scene(circuit: &CircuitData, library: &Library) -> Schematic {
    let cache: Rc<RefCell<HashMap<String, Option<CircuitData>>>> =
        Rc::new(RefCell::new(HashMap::new()));
    Schematic::from_circuit_with_loader(circuit, |name| {
        let mut map = cache.borrow_mut();
        if let Some(entry) = map.get(name) {
            entry.clone()
        } else {
            let loaded = library.load(name).ok();
            map.insert(name.to_string(), loaded.clone());
            loaded
        }
    })
}

/// Builds a sub-circuit containing only `selected` elements plus every wire
/// electrically connected to them (through shared endpoints or T-junctions).
/// Returns `(partial, kept_element_indices, kept_wire_indices)`.
fn partial_circuit(
    circuit: &CircuitData,
    library: &Library,
    selected: &[usize],
) -> Option<(CircuitData, Vec<usize>, Vec<usize>)> {
    let mut keep_el = vec![false; circuit.elements.len()];
    for &i in selected {
        if i < keep_el.len() {
            keep_el[i] = true;
        }
    }
    if !keep_el.iter().any(|&k| k) {
        return None;
    }
    let scene = build_scene(circuit, library);
    let mut keep_wire = vec![false; circuit.wires.len()];
    let mut frontier: Vec<(i64, i64)> = Vec::new();
    for (wi, _, _) in scene.wire_attachments(selected) {
        if wi < keep_wire.len() && !keep_wire[wi] {
            keep_wire[wi] = true;
            frontier.push(circuit.wires[wi].p1);
            frontier.push(circuit.wires[wi].p2);
        }
    }
    let on_kept_segment = |p: (i64, i64), keep: &[bool]| -> bool {
        let p = digital_scene::Vec2::new(p.0 as f32, p.1 as f32);
        circuit.wires.iter().enumerate().any(|(wi, w)| {
            keep[wi]
                && digital_scene::geom::point_segment_distance(
                    p,
                    digital_scene::Vec2::new(w.p1.0 as f32, w.p1.1 as f32),
                    digital_scene::Vec2::new(w.p2.0 as f32, w.p2.1 as f32),
                ) < 0.5
        })
    };
    loop {
        let mut added = false;
        for (wi, w) in circuit.wires.iter().enumerate() {
            if keep_wire[wi] {
                continue;
            }
            if frontier.iter().any(|&p| p == w.p1 || p == w.p2)
                || on_kept_segment(w.p1, &keep_wire)
                || on_kept_segment(w.p2, &keep_wire)
            {
                keep_wire[wi] = true;
                frontier.push(w.p1);
                frontier.push(w.p2);
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    let elements: Vec<usize> = (0..circuit.elements.len())
        .filter(|&i| keep_el[i])
        .collect();
    let wires: Vec<usize> = (0..circuit.wires.len()).filter(|&i| keep_wire[i]).collect();
    let partial = CircuitData {
        version: circuit.version.clone(),
        attributes: circuit.attributes.clone(),
        elements: elements
            .iter()
            .map(|&i| circuit.elements[i].clone())
            .collect(),
        wires: wires.iter().map(|&i| circuit.wires[i]).collect(),
        origin: circuit.origin.clone(),
    };
    Some((partial, elements, wires))
}

fn default_attr_to_value(a: &DefaultAttr) -> AttrValue {
    match a {
        DefaultAttr::Text(s) => AttrValue::Text(s.clone()),
        DefaultAttr::Int(i) => AttrValue::Text(i.to_string()),
    }
}

fn pick_dig_file(title: &str, save: bool) -> Option<PathBuf> {
    let mut dlg = rfd::FileDialog::new().add_filter("Digital (.dig)", &["dig"]);
    if !title.is_empty() {
        dlg = dlg.set_title(title);
    }
    if save {
        dlg.save_file()
    } else {
        dlg.pick_file()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BtnKind {
    Primary,
    Secondary,
    Ghost,
    Tool,
    ToolActive,
    Selected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WinAction {
    Minimize,
    Zoom,
    Close,
}

struct ButtonStyle {
    bg: Rgba,
    fg: Rgba,
    border: Rgba,
    hover_bg: Rgba,
    hover_fg: Rgba,
    hover_border: Rgba,
}

fn button_style(theme: &Theme, kind: BtnKind) -> ButtonStyle {
    let tk = &theme.tokens;
    let glass = skin::is_modern(theme);
    match kind {
        BtnKind::Primary => ButtonStyle {
            bg: tk.accent,
            fg: tk.accent_ink,
            border: if glass {
                skin::mix(tk.accent, tk.glass_rim, 0.35)
            } else {
                skin::alpha(tk.ink, 0.12)
            },
            hover_bg: skin::mix(tk.accent, tk.ink, 0.10),
            hover_fg: tk.accent_ink,
            hover_border: if glass {
                tk.glass_rim
            } else {
                skin::alpha(tk.ink, 0.16)
            },
        },
        BtnKind::Secondary => ButtonStyle {
            bg: if glass { tk.glass } else { tk.raised },
            fg: tk.ink,
            border: if glass { tk.glass_border } else { tk.line },
            hover_bg: if glass {
                skin::mix(tk.glass, tk.glass_rim, 0.35)
            } else {
                tk.hover
            },
            hover_fg: tk.ink,
            hover_border: if glass { tk.glass_rim } else { tk.line_strong },
        },
        BtnKind::Ghost | BtnKind::Tool => ButtonStyle {
            bg: skin::alpha(tk.raised, 0.0),
            fg: tk.ink2,
            border: skin::alpha(tk.line, 0.0),
            hover_bg: if glass {
                skin::mix(tk.glass, tk.glass_rim, 0.30)
            } else {
                skin::alpha(tk.ink, 0.06)
            },
            hover_fg: tk.ink,
            hover_border: skin::alpha(tk.line, 0.0),
        },
        BtnKind::ToolActive | BtnKind::Selected => ButtonStyle {
            bg: tk.selection,
            fg: tk.selection_ink,
            border: tk.selection_border,
            hover_bg: skin::mix(tk.selection, tk.glass_rim, 0.35),
            hover_fg: tk.selection_ink,
            hover_border: tk.selection_border,
        },
    }
}

fn styled_button_ex(
    el: Stateful<Div>,
    id: impl Into<ElementId>,
    theme: &Theme,
    kind: BtnKind,
    hovered: bool,
    full: bool,
) -> gpui::SpringAnimationElement<Stateful<Div>> {
    let s = button_style(theme, kind);
    let active_bg = s.hover_bg;
    let mut el = el
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .h(px(theme.layout.control))
        .px(px(theme.sizes.sm + 2.0))
        .rounded(px(theme.radii.sm))
        .border_1()
        .bg(s.bg)
        .border_color(s.border)
        .text_color(s.fg)
        .text_size(px(theme.sizes.sm))
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .active(move |st| {
            st.bg(active_bg)
                .opacity(0.92)
                .shadow(skin::press_shadow(theme))
        });
    if matches!(kind, BtnKind::ToolActive | BtnKind::Selected) {
        el = el.shadow(skin::selection_shadows(theme));
    } else if matches!(kind, BtnKind::Primary | BtnKind::Secondary) {
        el = el.shadow(skin::shadow_sm(theme));
    }
    if full {
        el = el.w_full();
    }
    skin::spring_hover(
        el,
        id,
        hovered,
        s.bg,
        s.hover_bg,
        s.border,
        s.hover_border,
        s.fg,
        s.hover_fg,
    )
}

fn styled_button(
    el: Stateful<Div>,
    id: impl Into<ElementId>,
    theme: &Theme,
    kind: BtnKind,
    hovered: bool,
) -> gpui::SpringAnimationElement<Stateful<Div>> {
    styled_button_ex(el, id, theme, kind, hovered, false)
}

fn kv_row(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    theme: &Theme,
    mono: bool,
) -> Div {
    let label = label.into();
    let value = value.into();
    let mono_font = theme.fonts.mono.clone();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .mx(px(theme.radii.xs))
        .px(px(theme.sizes.sm))
        .py(px(4.))
        .rounded(px(theme.radii.xs + 1.0))
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(theme.tokens.ink2)
                .child(label),
        )
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.tokens.ink)
                .when(mono, |d| d.font_family(mono_font))
                .child(value),
        )
}
fn section_header(
    title: impl Into<SharedString>,
    meta: impl Into<SharedString>,
    theme: &Theme,
) -> Div {
    let title = title.into();
    let meta = meta.into();
    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(theme.layout.panel_header))
        .px(px(theme.sizes.sm + 2.0))
        .child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.tokens.ink)
                .child(title),
        )
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(theme.tokens.ink3)
                .child(meta),
        )
}
fn overlay_scrim(theme: &Theme, centered: bool) -> Div {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(theme.tokens.scrim)
        .flex()
        .flex_col()
        .items_center()
        .when(centered, |d| d.justify_center())
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
}
thread_local! {
    static REMOTE_SIM: RefCell<Option<Simulation>> = const { RefCell::new(None) };
}

struct AppRemoteBackend {
    circuit: CircuitData,
    library: Library,
}

impl AppRemoteBackend {
    fn with_sim<R>(
        &self,
        f: impl FnOnce(&mut Simulation) -> Result<R, String>,
    ) -> Result<R, String> {
        REMOTE_SIM.with(|cell| {
            let mut guard = cell.borrow_mut();
            if guard.is_none() {
                *guard = Some(Simulation::new(&self.circuit, &self.library)?);
            }
            let sim = guard.as_mut().expect("remote simulation");
            f(sim)
        })
    }
}

impl RemoteBackend for AppRemoteBackend {
    fn step(&self) -> Result<Option<String>, String> {
        self.with_sim(|sim| {
            sim.step();
            Ok(None)
        })
    }

    fn clock(&self) -> Result<Option<String>, String> {
        self.with_sim(|sim| {
            sim.step();
            Ok(None)
        })
    }

    fn start(&self, file: &str) -> Result<(), String> {
        self.with_sim(|sim| {
            digital_components::preload_program_memory(sim.model_mut(), None, file, false)
                .map_err(|e| e.message)?;
            sim.run();
            Ok(())
        })
    }

    fn debug(&self, file: &str) -> Result<(), String> {
        self.start(file)
    }

    fn run(&self) -> Result<Option<String>, String> {
        self.with_sim(|sim| {
            sim.run();
            Ok(None)
        })
    }

    fn stop(&self) -> Result<(), String> {
        self.with_sim(|sim| {
            sim.stop();
            Ok(())
        })
    }

    fn measure(&self) -> Result<Vec<(String, i64)>, String> {
        self.with_sim(|sim| {
            let model = sim.model();
            Ok(model
                .signals
                .iter()
                .map(|s| (s.name.clone(), s.value_high_z_zero() as i64))
                .collect())
        })
    }
}

/// Main application shell view.
pub struct Shell {
    focus_handle: FocusHandle,
    config: AppConfig,
    system_dark: bool,
    lang: Language,
    theme_choice: ThemeChoice,
    theme_fade: ThemeFade,
    doc: SchematicDocument,
    sim_library: Library,
    sim: Option<Simulation>,
    sim_scope: Option<SimScope>,
    audit_overlay_open: bool,
    audit_menu_open: bool,
    last_sim_tick: Instant,
    sim_clock: Instant,
    run_transition: Option<Instant>,
    canvas: Entity<SchematicCanvas>,
    tool: CanvasTool,
    selected_elements: Vec<usize>,
    selected_wires: Vec<usize>,
    clipboard: Option<ClipboardFragment>,
    label_input: Entity<TextInput>,
    label_input_for: Option<usize>,
    label_dirty: bool,
    search_input: Entity<TextInput>,
    library_query: String,
    library_circuits: Vec<LibraryCircuit>,
    collapsed_cats: [bool; 10],
    lib_toggle: Option<LibToggle>,
    extra_lib_dirs: Vec<PathBuf>,
    view_mode: ViewMode,
    left_visible: bool,
    right_visible: bool,
    open_menu: Option<usize>,
    palette_dialog: Option<Entity<CommandPaletteDialog>>,
    refocus_canvas: bool,
    focus_overlay: bool,
    settings_dialog: Option<Entity<SettingsDialog>>,
    shortcuts_dialog: Option<Entity<ShortcutsDialog>>,
    about_dialog: Option<Entity<AboutDialog>>,
    toasts: Toasts,
    test_rows: Vec<TestCaseRow>,
    test_selected: Option<usize>,
    test_filter: TestFilter,
    test_summary: Option<TestSummary>,
    test_file: Option<String>,
    remote_server: Option<RemoteServer>,
    update_rx: Option<Receiver<Result<UpdateStatus, UpdateError>>>,
    fsm_view: Option<Entity<FsmView>>,
    hdl_view: Option<Entity<HdlView>>,
    truth_view: Option<Entity<TruthView>>,
    analysis_view: Option<Entity<AnalysisView>>,
    data_view: Option<Entity<DataView>>,
    data_target: Option<usize>,
    attr_view: Option<Entity<AttrView>>,
    attr_target: Option<usize>,
    plugin_view: Option<Entity<PluginView>>,
    help_view: Option<Entity<HelpView>>,
    expr_view: Option<Entity<ExprView>>,
    periph_view: Option<Entity<PeriphView>>,
    test_editor_view: Option<Entity<TestEditorView>>,
    test_runner_view: Option<Entity<TestRunnerView>>,
    find_panel: Option<Entity<FindPanel>>,
    shape_view: Option<Entity<ShapeEditorView>>,
    generic_dialog: Option<Entity<GenericDialog>>,
    tutorial_view: Option<Entity<TutorialView>>,
    export_dialog: Option<Entity<ExportDialog>>,
    error_dialog: Option<Entity<ErrorDialog>>,
    data_table_view: Option<Entity<DataTableView>>,
    graph_view: Option<Entity<GraphView>>,
    stats_view: Option<Entity<StatsView>>,
    prompt_dialog: Option<Entity<TextPromptDialog>>,
    prompt_action: Option<PromptAction>,
    item_picker: Option<Entity<ItemPickerDialog>>,
    item_picker_candidates: Vec<usize>,
    circuit_props_dialog: Option<Entity<CircuitPropsDialog>>,
    atf_dialog: Option<Entity<AtfDialog>>,
    optimizer_dialog: Option<Entity<OptimizerDialog>>,
    measurement_ordering: Vec<String>,
    toolchain: Option<digital_hdl::Configuration>,
    toolchain_menu: Option<digital_hdl::ToolchainMenu>,
    toolchain_open: bool,
    favorites: ViewFavorites,
    wave_view: Entity<WaveView>,
    wave_snapshot_version: u64,
    status_note: Option<String>,
    pending_palette_command: Option<CommandId>,
    pending_open_path: Option<PathBuf>,
    pending_restore_row: Option<(PathBuf, usize)>,
    palette_needs_focus: bool,
    hovered: Option<u64>,
    menu_bounds: Rc<RefCell<Vec<gpui::Bounds<gpui::Pixels>>>>,
    menu_seq: u64,
    overlay_seq: u64,
    applied_backdrop: Option<WindowBackgroundAppearance>,
    confirm_close: bool,
    pending_close: Option<PendingClose>,
    allow_close: bool,
    close_hook_installed: bool,
    demo_mode: bool,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        initial_path: Option<PathBuf>,
        extra_lib_dirs: Vec<PathBuf>,
        experimental: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut config = config::load();
        if experimental {
            config.experimental_mode = true;
        }
        let lang = config.language;
        let system_dark = is_dark_window(window);
        let initial_theme = config.theme.resolve(system_dark);
        Theme::init(cx, initial_theme);
        Theme::set_font_scale(cx, config.effective_font_scale());
        let theme_fade = ThemeFade::new(initial_theme);

        let initial_special = initial_path.as_ref().filter(|p| {
            matches!(
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .as_deref(),
                Some("fsm") | Some("tru")
            )
        });
        let doc = if initial_special.is_some() {
            SchematicDocument::new_empty()
        } else {
            initial_path
                .as_ref()
                .and_then(|p| SchematicDocument::open(p).ok())
                .unwrap_or_else(SchematicDocument::new_empty)
        };
        let mut cfg = config;
        if let Some(p) = doc.path.clone() {
            cfg.add_recent(&p);
            let _ = config::save(&cfg);
        }

        let sim_library = build_sim_library(doc.path.as_deref(), &extra_lib_dirs);
        let library_circuits = scan_library_dirs(&library_dirs_with_extra(
            doc.path.as_deref(),
            cfg.library_path_buf().as_deref(),
        ));
        let sim = Simulation::new(doc.circuit(), &sim_library).ok();
        let scene = build_scene(doc.circuit(), &sim_library);
        let t_spec = theme_spec(initial_theme);
        let font_ui = Theme::of(cx).fonts.ui.clone();
        let font_mono = Theme::of(cx).fonts.mono.clone();
        let canvas = cx.new(|cx| {
            SchematicCanvas::new(
                scene,
                palette_from_tokens(&t_spec.tokens),
                font_ui,
                font_mono,
                cx,
            )
        });

        let label_input = cx.new(|cx| TextInput::new(t(lang, "inspector.edit_label"), cx));
        let search_input = cx.new(|cx| TextInput::new(t(lang, "panel.search_placeholder"), cx));

        let mut subs = Vec::new();
        subs.push(
            cx.subscribe(&canvas, |this: &mut Self, _c, ev: &CanvasEvent, cx| {
                this.on_canvas_event(ev, cx)
            }),
        );
        subs.push(cx.subscribe(
            &label_input,
            |this: &mut Self, _i, ev: &TextInputEvent, cx| match ev {
                TextInputEvent::Changed(_) => {
                    this.label_dirty = true;
                    cx.notify();
                }
                TextInputEvent::Submitted(text) => {
                    this.apply_label_text(text.clone(), cx);
                }
            },
        ));
        subs.push(cx.subscribe(
            &search_input,
            |this: &mut Self, _i, ev: &TextInputEvent, cx| {
                if let TextInputEvent::Changed(q) = ev {
                    this.library_query = q.clone();
                    cx.notify();
                }
            },
        ));

        let left_visible = cfg.left_panel || cfg.default_tree_select;
        let right_visible = cfg.right_panel;
        let theme_choice = cfg.theme;
        let wave_view = cx.new(|cx| WaveView::new(lang, cx));
        subs.push(cx.subscribe(
            &wave_view,
            |this: &mut Self, _v, ev: &WaveViewEvent, cx| match ev {
                WaveViewEvent::Close => {}
                WaveViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
            },
        ));
        let favorites = ViewFavorites::load_from_document(&doc);
        let mut shell = Self {
            focus_handle: cx.focus_handle(),
            config: cfg,
            system_dark,
            lang,
            theme_choice,
            theme_fade,
            doc,
            sim_library,
            sim,
            sim_scope: None,
            audit_overlay_open: false,
            audit_menu_open: false,
            last_sim_tick: Instant::now(),
            sim_clock: Instant::now(),
            run_transition: None,
            canvas,
            tool: CanvasTool::Select,
            selected_elements: Vec::new(),
            selected_wires: Vec::new(),
            clipboard: None,
            label_input,
            label_input_for: None,
            label_dirty: false,
            search_input,
            library_query: String::new(),
            library_circuits,
            collapsed_cats: [true; 10],
            lib_toggle: None,
            extra_lib_dirs,
            view_mode: ViewMode::Schematic,
            left_visible,
            right_visible,
            open_menu: None,
            palette_dialog: None,
            refocus_canvas: false,
            focus_overlay: false,
            settings_dialog: None,
            shortcuts_dialog: None,
            about_dialog: None,
            toasts: Toasts::new(),
            test_rows: Vec::new(),
            test_selected: None,
            test_filter: TestFilter::All,
            test_summary: None,
            test_file: None,
            remote_server: None,
            update_rx: None,
            fsm_view: None,
            hdl_view: None,
            truth_view: None,
            analysis_view: None,
            data_view: None,
            data_target: None,
            attr_view: None,
            attr_target: None,
            plugin_view: None,
            help_view: None,
            expr_view: None,
            periph_view: None,
            test_editor_view: None,
            test_runner_view: None,
            find_panel: None,
            shape_view: None,
            generic_dialog: None,
            tutorial_view: None,
            export_dialog: None,
            error_dialog: None,
            data_table_view: None,
            graph_view: None,
            stats_view: None,
            prompt_dialog: None,
            prompt_action: None,
            item_picker: None,
            item_picker_candidates: Vec::new(),
            circuit_props_dialog: None,
            atf_dialog: None,
            optimizer_dialog: None,
            measurement_ordering: Vec::new(),
            toolchain: None,
            toolchain_menu: None,
            toolchain_open: false,
            favorites,
            wave_view,
            wave_snapshot_version: 0,
            status_note: None,
            pending_palette_command: None,
            pending_open_path: initial_special.cloned(),
            pending_restore_row: None,
            palette_needs_focus: false,
            hovered: None,
            menu_bounds: Rc::new(RefCell::new(Vec::new())),
            menu_seq: 0,
            overlay_seq: 0,
            applied_backdrop: None,
            confirm_close: false,
            pending_close: None,
            allow_close: false,
            close_hook_installed: false,
            demo_mode: false,
            _subscriptions: subs,
        };
        shell.apply_canvas_grid(cx);
        shell.canvas.update(cx, |c, cx| c.reset_zoom(cx));
        shell.sync_label_input(cx);
        if shell.config.prune_missing() > 0 {
            let _ = config::save(&shell.config);
        }
        shell.reload_toolchain(cx);
        if shell.config.remote_enabled {
            shell.toggle_remote(cx);
        }
        if shell.config.check_update_on_startup {
            shell.check_update(cx);
        }
        if !shell.config.tutorial_seen {
            shell.open_tutorial(window, cx);
        }
        let handle = shell.canvas.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        if let Some(name) = audit::startup_overlay() {
            shell.audit_open(&name, window, cx);
        }
        shell
    }

    /// Opens an overlay by name for the real-machine interaction audit
    /// (`DIGITAL_RS_AUDIT_OPEN`). Unknown names are ignored.
    fn audit_open(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_elements.is_empty() && !self.doc.circuit().elements.is_empty() {
            self.selected_elements = vec![0];
        }
        match name {
            "settings" => self.open_settings(cx),
            "palette" => self.open_palette(cx),
            "shortcuts" => self.open_shortcuts(cx),
            "about" => self.open_about(cx),
            "help" => self.open_help_center(cx),
            "tutorial" => self.open_tutorial(window, cx),
            "plugin" => self.open_plugin_manager(cx),
            "hdl" => self.open_hdl_export(cx),
            "fsm" => self.open_fsm_editor(cx),
            "truth" => self.open_truth_table(cx),
            "analysis" => self.open_analysis_view(None, cx),
            "data_table" => self.open_data_table(cx),
            "graph" => self.open_graph_view(cx),
            "stats" => self.open_stats_view(cx),
            "test_runner" => self.open_test_runner(cx),
            "test_editor" => self.open_test_editor(cx),
            "shape" => self.open_custom_shape_editor(window, cx),
            "expr" => self.open_expr_dialog(cx),
            "periph" => self.open_peripherals(cx),
            "export" => self.open_export_dialog(cx),
            "circuit_props" => self.open_circuit_props(cx),
            "atf" => self.open_atf_export(cx),
            "find" => self.open_find_panel(window, cx),
            "attributes" => self.open_attributes(cx),
            "data_editor" => self.open_data_editor(cx),
            "generic" => self.open_generic_dialog(window, cx),
            _ => {}
        }
        audit::log(&format!("audit_open {name}"));
    }

    fn show_toast(&mut self, msg: impl Into<String>, tone: ToastTone, cx: &mut Context<Self>) {
        let msg = msg.into();
        audit::log(&format!("toast {msg}"));
        self.toasts.show(Toast::new(msg, tone, Instant::now()));
        cx.notify();
    }

    fn apply_canvas_grid(&self, cx: &mut Context<Self>) {
        let show = self.config.show_grid;
        let font_scale = self.config.effective_font_scale();
        let show_wire_width = self.config.show_wire_width;
        let ieee = self.config.ieee_shapes;
        let thin = self.config.thin_lines;
        let mac = self.config.mac_mouse;
        let snap = self.config.snap_to_grid;
        let wheel = self.config.wheel_zoom;
        let pin_names = self.config.show_pin_names;
        self.canvas.update(cx, |c, cx| {
            c.set_show_grid(show, true, cx);
            c.set_view_options(font_scale, show_wire_width, ieee, thin, mac, cx);
            c.set_edit_options(snap, wheel, pin_names, cx);
        });
    }

    fn wire_widths(&self) -> Vec<Option<u32>> {
        let Some(sim) = self.sim.as_ref() else {
            return Vec::new();
        };
        let raw = sim.wire_widths();
        match &self.sim_scope {
            Some(scope) => {
                let mut out = vec![None; self.doc.circuit().wires.len()];
                for (pi, &fi) in scope.wires.iter().enumerate() {
                    if let Some(w) = raw.get(pi) {
                        out[fi] = *w;
                    }
                }
                out
            }
            None => raw,
        }
    }

    fn wire_levels(&self) -> Vec<Option<u8>> {
        let Some(sim) = self.sim.as_ref() else {
            return Vec::new();
        };
        let raw: Vec<Option<u8>> = sim
            .wire_states()
            .into_iter()
            .map(|w| w.map(level_u8))
            .collect();
        match &self.sim_scope {
            Some(scope) => {
                let mut out = vec![None; self.doc.circuit().wires.len()];
                for (pi, &fi) in scope.wires.iter().enumerate() {
                    if let Some(w) = raw.get(pi) {
                        out[fi] = *w;
                    }
                }
                out
            }
            None => raw,
        }
    }

    fn element_levels(&self) -> Vec<Option<u8>> {
        let Some(sim) = self.sim.as_ref() else {
            return Vec::new();
        };
        let raw = sim.element_levels();
        match &self.sim_scope {
            Some(scope) => {
                let mut out = vec![None; self.doc.circuit().elements.len()];
                for (pi, &fi) in scope.elements.iter().enumerate() {
                    if let Some(l) = raw.get(pi) {
                        out[fi] = *l;
                    }
                }
                out
            }
            None => raw,
        }
    }

    fn refresh_canvas_levels(&mut self, cx: &mut Context<Self>) {
        let levels = self.wire_levels();
        let widths = self.wire_widths();
        let element_levels = self.element_levels();
        self.canvas.update(cx, |c, cx| {
            c.set_wire_levels(levels, cx);
            c.set_wire_widths(widths, cx);
            c.set_element_levels(element_levels, cx);
        });
    }

    fn rebuild_sim(&mut self, cx: &mut Context<Self>) {
        self.rebuild_sim_scoped(None, cx);
    }

    fn rebuild_sim_scoped(&mut self, scope: Option<SimScope>, cx: &mut Context<Self>) {
        let circuit = self.doc.circuit().clone();
        let library = self.sim_library.clone();
        let (built, scope) = match scope {
            Some(scope) => match partial_circuit(&circuit, &library, &scope.elements) {
                Some((partial, elements, wires)) => (
                    Simulation::new(&partial, &library),
                    Some(SimScope { elements, wires }),
                ),
                None => (Simulation::new(&circuit, &library), None),
            },
            None => (Simulation::new(&circuit, &library), None),
        };
        match built {
            Ok(mut sim) => {
                sim.model_mut()
                    .set_recover_from_oscillation(self.config.oscillation_recovery);
                sim.model_mut().set_max_step_count(self.config.max_steps);
                if !self.measurement_ordering.is_empty() {
                    self.measurement_ordering =
                        sim.apply_measurement_ordering(&self.measurement_ordering);
                }
                self.sim = Some(sim);
                self.sim_scope = scope;
                self.status_note = None;
            }
            Err(err) => {
                self.status_note = Some(err);
                self.sim = None;
                self.sim_scope = None;
            }
        }
        self.clear_fsm_running(cx);
        if let Some(v) = &self.periph_view {
            v.update(cx, |v, cx| v.on_simulation_stopped(cx));
        }
        self.refresh_canvas_levels(cx);
    }

    /// True when the schematic has no elements to simulate.
    fn circuit_is_empty(&self) -> bool {
        self.doc.circuit().elements.is_empty()
    }

    fn sim_running(&self) -> bool {
        self.sim
            .as_ref()
            .map(|s| s.is_running() || s.is_real_time_running())
            .unwrap_or(false)
    }

    /// Editing commands and theme switches are locked while the simulation
    /// runs; the user stops the simulation first.
    fn command_disabled(&self, cmd: CommandId) -> bool {
        if !self.sim_running() {
            return false;
        }
        use CommandId as C;
        matches!(
            cmd,
            C::New
                | C::Open
                | C::Close
                | C::ImportSvg
                | C::Undo
                | C::Redo
                | C::Cut
                | C::Paste
                | C::Duplicate
                | C::Delete
                | C::ToolWire
                | C::ToolLabel
                | C::WireModeRect
                | C::WireModeDiag
                | C::Rotate
                | C::FlipWire
                | C::SplitWire
                | C::PlaceTunnel
                | C::PipetteCopy
                | C::PipetteReplace
                | C::ProgramElement
                | C::DataEditor
                | C::Attributes
                | C::RestoreFuses
                | C::InsertAsNew
                | C::CircuitProps
                | C::AtfExport
                | C::TestEditor
                | C::CustomShape
                | C::GenericArgs
                | C::NumberingWizard
                | C::LabelPins
                | C::AddPrefix
                | C::RemovePrefix
                | C::RemovePinNumbers
                | C::ThemeSystem
                | C::ThemeClearLight
                | C::ThemeClearDark
                | C::ThemeFrostLight
                | C::ThemeFrostDark
                | C::ThemeInkline
                | C::ThemeGraphite
                | C::ThemeBlueprint
                | C::ThemePhosphor
        )
    }

    /// Maps a simulation element index back to the full-circuit index.
    fn sim_element_to_full(&self, sim_idx: usize) -> usize {
        self.sim_scope
            .as_ref()
            .and_then(|s| s.elements.get(sim_idx).copied())
            .unwrap_or(sim_idx)
    }

    /// Maps a full-circuit element index to the active simulation's index.
    fn full_element_to_sim(&self, full: usize) -> Option<usize> {
        match &self.sim_scope {
            Some(scope) => scope.elements.iter().position(|&i| i == full),
            None => Some(full),
        }
    }

    /// Starts the simulation: the whole circuit by default, or only the
    /// selected elements (partial simulation) when a selection exists.
    fn start_simulation(&mut self, cx: &mut Context<Self>) {
        if self.circuit_is_empty() {
            audit::log("sim_empty");
            self.show_toast(t(self.lang, "toast.sim_empty"), ToastTone::Info, cx);
            return;
        }
        let selected: Vec<usize> = self
            .selected_elements
            .iter()
            .copied()
            .filter(|&i| i < self.doc.circuit().elements.len())
            .collect();
        let partial = !selected.is_empty();
        let need_rebuild = match (&self.sim, &self.sim_scope) {
            (None, _) => true,
            (Some(_), Some(scope)) => !partial || scope.elements != selected,
            (Some(_), None) => partial,
        };
        if need_rebuild {
            let scope = if partial {
                Some(SimScope {
                    elements: selected.clone(),
                    wires: Vec::new(),
                })
            } else {
                None
            };
            self.rebuild_sim_scoped(scope, cx);
        }
        let realtime = self.config.realtime_clock;
        let mut toast: Option<(String, ToastTone)> = None;
        let mut started = false;
        if let Some(sim) = &mut self.sim {
            if sim.is_running() || sim.is_real_time_running() {
                sim.stop();
            }
            if realtime && sim.has_real_time_clock() {
                match sim.start_real_time() {
                    Ok(()) => {
                        started = true;
                        toast = Some((
                            t(self.lang, "toast.realtime_started").to_owned(),
                            ToastTone::Ok,
                        ));
                    }
                    Err(err) => toast = Some((err, ToastTone::Err)),
                }
            } else {
                sim.run();
                started = true;
                let count = self.sim_scope.as_ref().map(|s| s.elements.len());
                match count {
                    Some(n) => audit::log(&format!("sim_start partial {n}")),
                    None => audit::log("sim_start full"),
                }
                toast = Some(match count {
                    Some(n) => (
                        format!("{} ({})", t(self.lang, "toast.sim_started_partial"), n),
                        ToastTone::Ok,
                    ),
                    None => (t(self.lang, "toast.sim_started").to_owned(), ToastTone::Ok),
                });
            }
        }
        if let Some((msg, tone)) = toast {
            self.show_toast(msg, tone, cx);
        }
        self.last_sim_tick = Instant::now();
        if started {
            self.sim_clock = Instant::now();
            self.run_transition = Some(Instant::now());
        }
        self.sync_settings_lock(cx);
        cx.notify();
    }

    /// Stops the simulation; a no-op (no toast) when nothing is running.
    fn stop_simulation(&mut self, cx: &mut Context<Self>) {
        let was_running = self
            .sim
            .as_ref()
            .map(|s| s.is_running() || s.is_real_time_running())
            .unwrap_or(false);
        if !was_running {
            return;
        }
        if let Some(s) = &mut self.sim {
            s.stop();
        }
        self.run_transition = None;
        audit::log("sim_stop");
        self.clear_fsm_running(cx);
        if let Some(v) = &self.periph_view {
            v.update(cx, |v, cx| v.on_simulation_stopped(cx));
        }
        self.show_toast(t(self.lang, "toast.sim_stopped"), ToastTone::Info, cx);
        self.sync_settings_lock(cx);
        cx.notify();
    }

    fn run_tests(&mut self, cx: &mut Context<Self>) {
        let cases = self.doc.circuit().test_cases();
        let circuit = self.doc.circuit().clone();
        let library = self.sim_library.clone();
        let mut rows: Vec<TestCaseRow> = Vec::new();
        let mut index = 0usize;
        for tc in &cases {
            index += 1;
            let label = if tc.label.trim().is_empty() {
                format!("unnamed{index}")
            } else {
                tc.label.clone()
            };
            let id = format!("tc-{index}");
            if !tc.enabled {
                rows.push(TestCaseRow::new(id, label, TestStatus::Skipped));
                continue;
            }
            let parsed = match digital_core::testing_parser::parse_test(&tc.test_data) {
                Ok(p) => p,
                Err(_) => {
                    rows.push(
                        TestCaseRow::new(id, label, TestStatus::Error)
                            .with_detail(t(self.lang, "tests.error").to_owned()),
                    );
                    continue;
                }
            };
            let tc_generic = tc.generic.as_deref().filter(|s| !s.is_empty());
            let model = match digital_components::create_model_with_testcase_generic(
                &circuit, &library, tc_generic,
            ) {
                Ok(m) => m,
                Err(e) => {
                    rows.push(
                        TestCaseRow::new(id, label, TestStatus::Error).with_detail(e.to_string()),
                    );
                    continue;
                }
            };
            match digital_core::testing_executor::run_test(&label, &parsed, model, false, None) {
                Ok(tr) => {
                    let total = tr.passed_count() + tr.failed_count();
                    if tr.all_passed() {
                        rows.push(
                            TestCaseRow::new(id, label, TestStatus::Passed).with_detail(format!(
                                "{}/{}",
                                tr.passed_count(),
                                total
                            )),
                        );
                    } else if tr.error_occurred {
                        let msg = tr
                            .error
                            .as_ref()
                            .map(|e| e.message.clone())
                            .unwrap_or_default();
                        rows.push(TestCaseRow::new(id, label, TestStatus::Error).with_detail(msg));
                    } else {
                        let mut row = TestCaseRow::new(id, label, TestStatus::Failed)
                            .with_detail(format!("{}%", tr.failed_percent()));
                        if let Some(fi) = tr.first_failed_row() {
                            row = row.with_line(fi + 1);
                            if let Some(tr_row) = tr.value_table().get_table_row(fi) {
                                row = row.with_actual(tr_row.values.join(" "));
                                if let Some(desc) = tr.value_table().get_description(fi) {
                                    row = row.with_expected(desc);
                                }
                            }
                        }
                        rows.push(row);
                    }
                }
                Err(e) => {
                    rows.push(
                        TestCaseRow::new(id, label, TestStatus::Error).with_detail(e.to_string()),
                    );
                }
            }
        }
        let summary = TestSummary::from_rows(&rows);
        self.test_summary = Some(summary.clone());
        self.test_rows = rows;
        self.test_selected = None;
        self.test_file = self
            .doc
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        if self.test_rows.is_empty() {
            self.show_toast(t(self.lang, "tests.no_cases"), ToastTone::Info, cx);
        } else {
            let passed = summary.passed.to_string();
            let failed = summary.failed.to_string();
            let msg = format_placeholders(t(self.lang, "tests.summary"), &[&passed, &failed]);
            let tone = if summary.failed > 0 {
                ToastTone::Warn
            } else {
                ToastTone::Ok
            };
            self.show_toast(msg, tone, cx);
        }
        cx.notify();
    }

    fn after_doc_edit(&mut self, cx: &mut Context<Self>) {
        self.test_rows.clear();
        self.test_summary = None;
        self.test_selected = None;
        self.wave_snapshot_version = 0;
        self.wave_view.update(cx, |v, cx| v.clear(cx));
        self.rebuild_sim(cx);
        let scene = build_scene(self.doc.circuit(), &self.sim_library);
        self.canvas.update(cx, |c, cx| c.set_scene(scene, cx));
        self.label_input_for = None;
        self.label_dirty = false;
        self.sync_label_input(cx);
        self.favorites = ViewFavorites::load_from_document(&self.doc);
        self.sync_lock_from_doc(cx);
    }

    fn sync_lock_from_doc(&mut self, cx: &mut Context<Self>) {
        let locked = self.doc.is_locked();
        self.canvas.update(cx, |c, cx| c.set_locked(locked, cx));
    }

    fn sync_label_input(&mut self, cx: &mut Context<Self>) {
        let single = if self.selected_elements.len() == 1 {
            Some(self.selected_elements[0])
        } else {
            None
        };
        self.label_input_for = single;
        self.label_dirty = false;
        let text = single
            .and_then(|i| self.doc.circuit().elements.get(i))
            .map(|el| el.attributes.label())
            .unwrap_or_default();
        self.label_input
            .update(cx, |input, cx| input.set_value(&text, cx));
    }

    fn apply_label_text(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(idx) = self.label_input_for
            && self.label_dirty
            && idx < self.doc.circuit().elements.len()
            && self.doc.circuit().elements[idx].attributes.label() != text
        {
            let el = &self.doc.circuit().elements[idx];
            if el.element_name == "Tunnel" {
                let old = el.attributes.string("NetName");
                let rename_labels = self.config.rename_tunnels;
                if self
                    .doc
                    .rename_tunnel_with_labels(&old, &text, rename_labels)
                    .is_ok()
                {
                    self.after_doc_edit(cx);
                }
            } else {
                let _ = self.doc.set_element_label(idx, &text);
                self.after_doc_edit(cx);
            }
        }
        cx.notify();
    }

    fn open_document_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("fsm") => {
                self.open_fsm_editor_with(Some(path.to_path_buf()), cx);
                self.focus_canvas(window, cx);
                return;
            }
            Some("tru") => {
                self.open_truth_table_path(path, cx);
                self.focus_canvas(window, cx);
                return;
            }
            _ => {}
        }
        match SchematicDocument::open(path) {
            Ok(doc) => {
                self.doc = doc;
                self.selected_elements.clear();
                self.selected_wires.clear();
                self.config.add_recent(path);
                let _ = config::save(&self.config);
                self.sim_library =
                    build_sim_library(self.doc.path.as_deref(), &self.extra_lib_dirs);
                self.library_circuits = scan_library_dirs(&library_dirs_with_extra(
                    self.doc.path.as_deref(),
                    self.config.library_path_buf().as_deref(),
                ));
                self.tool = CanvasTool::Select;
                self.rebuild_sim(cx);
                let scene = build_scene(self.doc.circuit(), &self.sim_library);
                self.canvas.update(cx, |c, cx| {
                    c.set_tool(CanvasTool::Select, cx);
                    c.set_scene(scene, cx);
                    c.reset_zoom(cx);
                    c.set_selection(Vec::new(), Vec::new(), cx);
                });
                self.sync_label_input(cx);
                self.find_panel = None;
                self.canvas.update(cx, |c, cx| c.clear_highlights(cx));
                self.favorites = ViewFavorites::load_from_document(&self.doc);
                self.sync_lock_from_doc(cx);
                self.show_toast(t(self.lang, "toast.opened"), ToastTone::Ok, cx);
            }
            Err(e) => {
                self.status_note = Some(e.clone());
                let title = t(self.lang, "error.open_failed").to_owned();
                self.open_error_dialog(title, e, None, cx);
            }
        }
        self.focus_canvas(window, cx);
    }

    fn save_document(&mut self, save_as: bool, window: &mut Window, cx: &mut Context<Self>) {
        let path = if save_as || self.doc.path.is_none() {
            pick_dig_file(t(self.lang, "dialog.save_dig"), true)
        } else {
            self.doc.path.clone()
        };
        if let Some(path) = path {
            let result = if self.doc.path.as_deref() == Some(path.as_path()) && !save_as {
                self.doc.save()
            } else {
                self.doc.save_as(&path)
            };
            match result {
                Ok(()) => {
                    self.config.add_recent(&path);
                    let _ = config::save(&self.config);
                    self.show_toast(t(self.lang, "toast.saved"), ToastTone::Ok, cx);
                }
                Err(e) => {
                    let title = t(self.lang, "error.save_failed").to_owned();
                    self.open_error_dialog(title, e, None, cx);
                }
            }
        }
        self.focus_canvas(window, cx);
    }

    fn ensure_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.doc.dirty {
            return true;
        }
        self.save_document(false, window, cx);
        !self.doc.dirty
    }

    fn focus_canvas(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.canvas.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    fn any_overlay_open(&self) -> bool {
        self.confirm_close
            || self.palette_dialog.is_some()
            || self.settings_dialog.is_some()
            || self.shortcuts_dialog.is_some()
            || self.about_dialog.is_some()
            || self.fsm_view.is_some()
            || self.hdl_view.is_some()
            || self.truth_view.is_some()
            || self.analysis_view.is_some()
            || self.data_view.is_some()
            || self.attr_view.is_some()
            || self.plugin_view.is_some()
            || self.help_view.is_some()
            || self.expr_view.is_some()
            || self.periph_view.is_some()
            || self.test_editor_view.is_some()
            || self.test_runner_view.is_some()
            || self.shape_view.is_some()
            || self.generic_dialog.is_some()
            || self.tutorial_view.is_some()
            || self.export_dialog.is_some()
            || self.error_dialog.is_some()
            || self.data_table_view.is_some()
            || self.graph_view.is_some()
            || self.stats_view.is_some()
            || self.prompt_dialog.is_some()
            || self.item_picker.is_some()
            || self.circuit_props_dialog.is_some()
            || self.atf_dialog.is_some()
            || self.optimizer_dialog.is_some()
    }

    fn close_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_dialog = None;
        self.settings_dialog = None;
        self.shortcuts_dialog = None;
        self.about_dialog = None;
        self.fsm_view = None;
        self.hdl_view = None;
        self.truth_view = None;
        self.analysis_view = None;
        self.data_view = None;
        self.attr_view = None;
        self.plugin_view = None;
        self.help_view = None;
        if let Some(v) = &self.periph_view {
            v.update(cx, |v, cx| v.close_all(cx));
        }
        self.periph_view = None;
        self.expr_view = None;
        self.test_editor_view = None;
        self.test_runner_view = None;
        self.find_panel = None;
        self.shape_view = None;
        self.generic_dialog = None;
        self.tutorial_view = None;
        self.export_dialog = None;
        self.error_dialog = None;
        self.data_table_view = None;
        self.graph_view = None;
        self.stats_view = None;
        self.prompt_dialog = None;
        self.prompt_action = None;
        self.item_picker = None;
        self.item_picker_candidates.clear();
        self.circuit_props_dialog = None;
        self.atf_dialog = None;
        self.optimizer_dialog = None;
        self.save_peripheral_config(cx);
        self.canvas.update(cx, |c, cx| c.clear_highlights(cx));
        self.open_menu = None;
        self.focus_canvas(window, cx);
        cx.notify();
    }

    fn open_palette(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        self.settings_dialog = None;
        self.shortcuts_dialog = None;
        self.about_dialog = None;
        let lang = self.lang;
        let rows = build_rows(lang, "", &self.library_circuits, &self.config.recent_files);
        let dlg = cx.new(|cx| CommandPaletteDialog::new(lang, cx));
        dlg.update(cx, |d, cx| d.set_rows(rows, cx));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &PaletteDialogEvent, cx| match ev {
                PaletteDialogEvent::Close => {
                    this.palette_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                PaletteDialogEvent::Execute(action) => {
                    let action = action.clone();
                    this.handle_palette_action(action, cx);
                }
                PaletteDialogEvent::QueryChanged(q) => {
                    let rows = build_rows(
                        this.lang,
                        q,
                        &this.library_circuits,
                        &this.config.recent_files,
                    );
                    if let Some(d) = &this.palette_dialog {
                        d.update(cx, |d, cx| d.set_rows(rows, cx));
                    }
                }
            },
        );
        self._subscriptions.push(sub);
        self.palette_dialog = Some(dlg);
        self.palette_needs_focus = true;
        cx.notify();
    }

    fn open_item_picker(&mut self, candidates: Vec<usize>, cx: &mut Context<Self>) {
        if candidates.is_empty() {
            return;
        }
        let lang = self.lang;
        let items: Vec<String> = candidates
            .iter()
            .map(|&i| {
                let el = &self.doc.circuit().elements[i];
                let label = el.attributes.label();
                let name = localized_element_name(lang, &el.element_name, &el.element_name);
                if label.is_empty() {
                    format!("{name} ({}, {})", el.pos.0, el.pos.1)
                } else {
                    format!("{name} · {label} ({}, {})", el.pos.0, el.pos.1)
                }
            })
            .collect();
        let title = t(lang, "item_picker.title").to_string();
        let dlg = cx.new(|cx| ItemPickerDialog::new(lang, title, items, cx));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &ItemPickerEvent, cx| match ev {
                ItemPickerEvent::Close => {
                    this.item_picker = None;
                    this.item_picker_candidates.clear();
                    this.refocus_canvas = true;
                    cx.notify();
                }
                ItemPickerEvent::Picked(index) => {
                    let picked = this.item_picker_candidates.get(*index).copied();
                    this.item_picker = None;
                    this.item_picker_candidates.clear();
                    if let Some(element) = picked {
                        this.selected_elements = vec![element];
                        this.selected_wires.clear();
                        this.canvas.update(cx, |c, cx| {
                            c.set_selection(vec![element], Vec::new(), cx);
                        });
                        this.sync_label_input(cx);
                    }
                    this.refocus_canvas = true;
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.item_picker_candidates = candidates;
        self.item_picker = Some(dlg);
        cx.notify();
    }

    fn open_optimizer_dialog(&mut self, fsm: digital_fsm::Fsm, cx: &mut Context<Self>) {
        let lang = self.lang;
        if let Err(err) = digital_fsm::Optimizer::new(&fsm) {
            self.show_toast(err.to_string(), ToastTone::Warn, cx);
            return;
        }
        let dlg = cx.new(|cx| OptimizerDialog::new(lang, fsm, cx).expect("optimizer validated"));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &OptimizerDialogEvent, cx| match ev {
                OptimizerDialogEvent::Close => {
                    this.optimizer_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                OptimizerDialogEvent::Apply { fsm } => {
                    if let Some(v) = &this.fsm_view {
                        let fsm = (**fsm).clone();
                        v.update(cx, |v, cx| v.apply_optimized_fsm(fsm, cx));
                        this.show_toast(t(this.lang, "fsm.optimized"), ToastTone::Ok, cx);
                    }
                    this.optimizer_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.optimizer_dialog = Some(dlg);
        cx.notify();
    }

    fn open_circuit_props(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang;
        let circuit = self.doc.circuit().clone();
        let dlg = cx.new(|cx| CircuitPropsDialog::new(lang, &circuit, cx));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &CircuitPropsEvent, cx| match ev {
                CircuitPropsEvent::Close => {
                    this.circuit_props_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                CircuitPropsEvent::Apply { changes } => {
                    let mut ok = true;
                    for (key, value) in changes {
                        let res = match value {
                            Some(v) => this.doc.set_circuit_attribute(key, v.clone()),
                            None => this.doc.remove_circuit_attribute(key),
                        };
                        if res.is_err() {
                            ok = false;
                        }
                    }
                    if ok {
                        this.after_doc_edit(cx);
                        this.show_toast(
                            t(this.lang, "toast.circuit_props_applied"),
                            ToastTone::Ok,
                            cx,
                        );
                    }
                    this.circuit_props_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.circuit_props_dialog = Some(dlg);
        cx.notify();
    }

    fn open_atf_export(&mut self, cx: &mut Context<Self>) {
        let lang = self.lang;
        let Some(table) = self.truth_table_for_export(cx) else {
            self.show_toast(t(lang, "atf.no_table"), ToastTone::Warn, cx);
            return;
        };
        let dir = self
            .doc
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let name = self
            .doc
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "project".to_string());
        let mut state = AtfExportState::new(dir, name);
        state.atmisp_path = self.config.toolchain_config.clone();
        let dlg = cx.new(|cx| AtfDialog::new(lang, table, state, cx));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &AtfDialogEvent, cx| match ev {
                AtfDialogEvent::Close => {
                    this.atf_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                AtfDialogEvent::StartAtmisp {
                    program,
                    args,
                    working_dir,
                } => {
                    match std::process::Command::new(program)
                        .args(args)
                        .current_dir(working_dir)
                        .spawn()
                    {
                        Ok(_) => {
                            this.show_toast(t(this.lang, "atf.atmisp_started"), ToastTone::Ok, cx)
                        }
                        Err(err) => this.show_toast(
                            format!("{}: {err}", t(this.lang, "atf.atmisp_failed")),
                            ToastTone::Err,
                            cx,
                        ),
                    }
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.atf_dialog = Some(dlg);
        cx.notify();
    }

    fn truth_table_for_export(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<digital_analysis::TruthTable> {
        if let Some(v) = &self.truth_view {
            return Some(v.read(cx).to_truth_table());
        }
        digital_analysis::analyse_truth_table(self.doc.circuit(), &self.sim_library).ok()
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        self.palette_dialog = None;
        self.shortcuts_dialog = None;
        self.about_dialog = None;
        let active = Theme::of(cx).id;
        let cfg = self.config.clone();
        let dlg = cx.new(|cx| SettingsDialog::new_with_config(&cfg, active, cx));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &SettingsDialogEvent, cx| match ev {
                SettingsDialogEvent::Close => {
                    this.settings_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                SettingsDialogEvent::SelectThemeChoice(choice) => {
                    this.set_theme_choice(*choice, cx);
                }
                SettingsDialogEvent::SelectLanguage(lang) => {
                    this.set_language(*lang, cx);
                }
                SettingsDialogEvent::ToggleGrid(show) => {
                    this.config.show_grid = *show;
                    let _ = config::save(&this.config);
                    this.apply_canvas_grid(cx);
                    this.refresh_settings_state(cx);
                }
                SettingsDialogEvent::SettingChanged { key, value } => {
                    if this.config.apply_setting(key, value) {
                        let _ = config::save(&this.config);
                        match *key {
                            "font_scale" => {
                                Theme::set_font_scale(cx, this.config.effective_font_scale());
                                this.apply_canvas_grid(cx);
                            }
                            "show_grid" | "show_wire_width" | "ieee_shapes" | "thin_lines"
                            | "mac_mouse" | "snap_to_grid" | "wheel_zoom" | "show_pin_names" => {
                                this.apply_canvas_grid(cx)
                            }
                            "library_path" => {
                                this.sim_library = build_sim_library(
                                    this.doc.path.as_deref(),
                                    &this.extra_lib_dirs,
                                );
                                this.library_circuits =
                                    scan_library_dirs(&library_dirs_with_extra(
                                        this.doc.path.as_deref(),
                                        this.config.library_path_buf().as_deref(),
                                    ));
                                this.after_doc_edit(cx);
                            }
                            "experimental_mode" => {
                                let on = this.config.experimental_mode;
                                if let Some(v) = &this.fsm_view {
                                    v.update(cx, |v, cx| v.set_experimental(on, cx));
                                }
                            }
                            "max_steps" | "oscillation_recovery" => {
                                if let Some(s) = &mut this.sim {
                                    s.model_mut().set_recover_from_oscillation(
                                        this.config.oscillation_recovery,
                                    );
                                    s.model_mut().set_max_step_count(this.config.max_steps);
                                }
                            }
                            "remote_enabled" | "remote_port" => {
                                if this.remote_server.is_some() {
                                    this.remote_server = None;
                                    if this.config.remote_enabled {
                                        this.toggle_remote(cx);
                                    }
                                } else if this.config.remote_enabled {
                                    this.toggle_remote(cx);
                                }
                            }
                            "toolchain_config" | "ghdl_path" | "iverilog_path" => {
                                this.reload_toolchain(cx);
                            }
                            _ => {}
                        }
                        this.refresh_settings_state(cx);
                    }
                }
            },
        );
        self._subscriptions.push(sub);
        self.settings_dialog = Some(dlg);
        self.sync_settings_lock(cx);
        cx.notify();
    }

    fn sync_settings_lock(&mut self, cx: &mut Context<Self>) {
        let locked = self.sim_running();
        if let Some(d) = &self.settings_dialog {
            d.update(cx, |d, cx| d.set_locked(locked, cx));
        }
    }

    fn refresh_settings_state(&mut self, cx: &mut Context<Self>) {
        let active = Theme::of(cx).id;
        let cfg = self.config.clone();
        if let Some(d) = &self.settings_dialog {
            d.update(cx, |d, cx| {
                d.update_config(&cfg, active, cx);
            });
        }
    }

    fn open_fsm_editor(&mut self, cx: &mut Context<Self>) {
        self.open_fsm_editor_with(None, cx);
    }

    fn open_fsm_editor_with(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let mut load_err: Option<String> = None;
        let view = cx.new(|cx| match &path {
            Some(p) => match FsmView::open_path(p, lang, cx) {
                Ok(v) => v,
                Err(e) => {
                    load_err = Some(e);
                    FsmView::new(lang, cx)
                }
            },
            None => FsmView::new(lang, cx),
        });
        if let Some(e) = load_err {
            self.show_toast(e, ToastTone::Err, cx);
        }
        self.install_fsm_view(view, cx);
    }

    fn open_hdl_export(&mut self, cx: &mut Context<Self>) {
        if self.doc.circuit().elements.is_empty() {
            self.show_toast(t(self.lang, "hdl.empty"), ToastTone::Info, cx);
            return;
        }
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| HdlView::new(lang, cx));
        let circuit = self.doc.circuit().clone();
        let library = self.sim_library.clone();
        view.update(cx, |v, cx| v.set_circuit(circuit, library, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &HdlViewEvent, cx| match ev {
                HdlViewEvent::Close => {
                    this.hdl_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                HdlViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.hdl_view = Some(view);
        cx.notify();
    }

    fn open_truth_table(&mut self, cx: &mut Context<Self>) {
        let table = if self.doc.circuit().elements.is_empty() {
            None
        } else {
            match digital_analysis::analyse_truth_table(self.doc.circuit(), &self.sim_library) {
                Ok(tt) => {
                    self.show_toast(t(self.lang, "truth.analyzed"), ToastTone::Ok, cx);
                    Some(tt)
                }
                Err(e) => {
                    self.show_toast(e.message.clone(), ToastTone::Warn, cx);
                    None
                }
            }
        };
        self.open_truth_table_with(table, cx);
    }

    fn open_truth_table_with(
        &mut self,
        table: Option<digital_analysis::TruthTable>,
        cx: &mut Context<Self>,
    ) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| match &table {
            Some(tt) => TruthView::from_table(tt, lang, cx),
            None => TruthView::new(lang, cx),
        });
        self.install_truth_view(view, cx);
    }

    fn open_truth_table_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| TruthView::new(lang, cx));
        let err = view.update(cx, |v, cx| v.open_path(path, cx).err());
        if let Some(e) = err {
            self.show_toast(e, ToastTone::Err, cx);
        }
        self.install_truth_view(view, cx);
    }

    fn install_truth_view(&mut self, view: Entity<TruthView>, cx: &mut Context<Self>) {
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &TruthViewEvent, cx| match ev {
                TruthViewEvent::Close => {
                    this.truth_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                TruthViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                TruthViewEvent::CreateCircuit(tt) => {
                    let options = digital_analysis::BuilderOptions::default();
                    match digital_analysis::builder::build_circuit_from_truth_table(tt, &options) {
                        Ok(circuit) => {
                            let xml = digital_analysis::builder::circuit_to_dig_xml(&circuit);
                            match SchematicDocument::from_xml(&xml) {
                                Ok(doc) => {
                                    this.doc = doc;
                                    this.selected_elements.clear();
                                    this.selected_wires.clear();
                                    this.after_doc_edit(cx);
                                    this.show_toast(
                                        t(this.lang, "truth.circuit_ready"),
                                        ToastTone::Ok,
                                        cx,
                                    );
                                }
                                Err(err) => {
                                    this.show_toast(err, ToastTone::Err, cx);
                                }
                            }
                        }
                        Err(e) => {
                            this.show_toast(e.message.clone(), ToastTone::Err, cx);
                        }
                    }
                }
            },
        );
        self._subscriptions.push(sub);
        self.truth_view = Some(view);
        cx.notify();
    }

    fn open_analysis_view(&mut self, kind: Option<AnalysisKind>, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let circuit = self.doc.circuit().clone();
        let library = self.sim_library.clone();
        let view = cx.new(|cx| AnalysisView::from_circuit(circuit, library, lang, cx));
        if let Some(kind) = kind {
            view.update(cx, |v, cx| {
                v.set_active(kind, cx);
                v.run(kind, cx);
            });
        }
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &AnalysisViewEvent, cx| match ev {
                AnalysisViewEvent::Close => {
                    this.analysis_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                AnalysisViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                AnalysisViewEvent::Run(_) => {}
            },
        );
        self._subscriptions.push(sub);
        self.analysis_view = Some(view);
        cx.notify();
    }

    fn open_find_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = &self.find_panel {
            v.update(cx, |v, cx| v.focus_find(window, cx));
            return;
        }
        let lang = self.lang;
        let view = cx.new(|cx| FindPanel::new(lang, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, v, ev: &FindPanelEvent, cx| match ev {
                FindPanelEvent::SearchRequested { center } => {
                    let circuit = this.doc.circuit().clone();
                    v.update(cx, |v, cx| v.search(&circuit, *center, cx));
                }
                FindPanelEvent::ResultsChanged {
                    matches,
                    current,
                    center,
                } => {
                    this.canvas.update(cx, |c, cx| {
                        c.highlight_elements(matches.clone(), cx);
                        c.set_highlight_current(*current, cx);
                        if *center && let Some(idx) = current {
                            c.center_on_element(*idx, cx);
                        }
                    });
                    this.selected_elements = current.iter().copied().collect();
                    let selection = this.selected_elements.clone();
                    this.canvas
                        .update(cx, |c, cx| c.set_selection(selection, Vec::new(), cx));
                    this.sync_label_input(cx);
                    cx.notify();
                }
                FindPanelEvent::Replaced { element, .. } => {
                    this.selected_elements = vec![*element];
                    this.after_doc_edit(cx);
                }
                FindPanelEvent::ReplacedAll { .. } => {
                    this.after_doc_edit(cx);
                }
                FindPanelEvent::ReplaceCurrentRequested => {
                    v.update(cx, |v, cx| v.replace_current(&mut this.doc, cx));
                }
                FindPanelEvent::ReplaceAllRequested => {
                    v.update(cx, |v, cx| v.replace_all(&mut this.doc, cx));
                }
                FindPanelEvent::Close => {
                    audit::log("find_close");
                    this.find_panel = None;
                    this.refocus_canvas = true;
                    this.canvas.update(cx, |c, cx| c.clear_highlights(cx));
                    cx.notify();
                }
                FindPanelEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.find_panel = Some(view.clone());
        audit::log("find_open");
        view.update(cx, |v, cx| v.focus_find(window, cx));
        cx.notify();
    }

    fn toggle_lock(&mut self, cx: &mut Context<Self>) {
        match self.doc.toggle_locked() {
            Ok(locked) => {
                self.sync_lock_from_doc(cx);
                let key = if locked {
                    "toast.locked"
                } else {
                    "toast.unlocked"
                };
                self.show_toast(t(self.lang, key), ToastTone::Info, cx);
            }
            Err(err) => self.show_toast(err, ToastTone::Err, cx),
        }
    }

    fn save_favorite(&mut self, slot: usize, cx: &mut Context<Self>) {
        let camera = self.canvas.read(cx).camera();
        match self.favorites.save(slot, &camera) {
            Ok(()) => {
                if let Err(err) = self.favorites.save_to_document(&mut self.doc) {
                    self.show_toast(err, ToastTone::Err, cx);
                    return;
                }
                self.after_doc_edit(cx);
                let msg =
                    format_placeholders(t(self.lang, "toast.favorite_saved"), &[&slot.to_string()]);
                self.show_toast(msg, ToastTone::Ok, cx);
            }
            Err(err) => self.show_toast(err, ToastTone::Err, cx),
        }
    }

    fn restore_favorite(&mut self, slot: usize, cx: &mut Context<Self>) {
        let Some(bookmark) = self.favorites.get(slot) else {
            let msg =
                format_placeholders(t(self.lang, "toast.favorite_empty"), &[&slot.to_string()]);
            self.show_toast(msg, ToastTone::Info, cx);
            return;
        };
        let mut camera = self.canvas.read(cx).camera();
        if bookmark.apply_to(&mut camera) {
            self.canvas.update(cx, |c, cx| c.set_camera(camera, cx));
            let msg = format_placeholders(
                t(self.lang, "toast.favorite_restored"),
                &[&slot.to_string()],
            );
            self.show_toast(msg, ToastTone::Info, cx);
        }
    }

    fn open_custom_shape_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let circuit = self.doc.circuit().clone();
        let view = cx.new(|cx| ShapeEditorView::from_circuit(&circuit, lang, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &ShapeEditorViewEvent, cx| match ev {
                ShapeEditorViewEvent::Close => {
                    this.shape_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                ShapeEditorViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Warn, cx);
                }
                ShapeEditorViewEvent::Apply(shape) => {
                    let _ = this
                        .doc
                        .set_circuit_attribute(CUSTOM_SHAPE_KEY, shape.to_attr());
                    let _ = this
                        .doc
                        .set_circuit_attribute(SHAPE_TYPE_KEY, shape_type_attr());
                    this.shape_view = None;
                    this.after_doc_edit(cx);
                    this.show_toast(t(this.lang, "toast.applied"), ToastTone::Ok, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.shape_view = Some(view.clone());
        window.focus(&view.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    fn open_generic_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&idx) = self.selected_elements.first() else {
            self.show_toast(t(self.lang, "generic.no_selection"), ToastTone::Info, cx);
            return;
        };
        let Some(el) = self.doc.circuit().elements.get(idx) else {
            return;
        };
        let existing = el
            .attributes
            .get(GENERIC_KEY)
            .map(|v| v.as_text().to_string());
        let child = self.sim_library.load(&el.element_name).ok();
        let Some(child) = child else {
            self.show_toast(t(self.lang, "generic.not_generic"), ToastTone::Warn, cx);
            return;
        };
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| GenericDialog::from_circuit(&child, existing.as_deref(), lang, cx));
        let sub = cx.subscribe(
            &view,
            move |this: &mut Self, v, ev: &GenericDialogEvent, cx| match ev {
                GenericDialogEvent::Close => {
                    this.generic_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                GenericDialogEvent::Apply(pairs) => {
                    let code = format_generic_args(pairs);
                    let _ = this
                        .doc
                        .set_element_attribute(idx, GENERIC_KEY, AttrValue::Text(code));
                    let _ = v;
                    this.generic_dialog = None;
                    this.after_doc_edit(cx);
                    this.show_toast(t(this.lang, "toast.applied"), ToastTone::Ok, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.generic_dialog = Some(view.clone());
        view.update(cx, |v, cx| v.focus_key_input(window, cx));
        cx.notify();
    }

    fn open_tutorial(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| TutorialView::new(lang, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &TutorialViewEvent, cx| match ev {
                TutorialViewEvent::Close
                | TutorialViewEvent::Skip
                | TutorialViewEvent::Finished => {
                    this.tutorial_view = None;
                    this.refocus_canvas = true;
                    if !this.config.tutorial_seen {
                        this.config.tutorial_seen = true;
                        let _ = config::save(&this.config);
                    }
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.tutorial_view = Some(view.clone());
        window.focus(&view.read(cx).focus_handle(cx), cx);
        cx.notify();
    }

    fn open_expr_dialog(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| ExprView::new(lang, cx));
        let (inputs, outputs) = self.circuit_port_names();
        view.update(cx, |v, cx| v.set_suggested_names(inputs, outputs, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &ExprViewEvent, cx| match ev {
                ExprViewEvent::Close => {
                    this.expr_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                ExprViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                ExprViewEvent::OpenTruthTable(tt) => {
                    this.expr_view = None;
                    this.open_truth_table_with(Some((**tt).clone()), cx);
                }
                ExprViewEvent::CreateCircuit { xml, name } => {
                    match SchematicDocument::from_xml(xml) {
                        Ok(doc) => {
                            this.doc = doc;
                            this.selected_elements.clear();
                            this.selected_wires.clear();
                            this.expr_view = None;
                            this.after_doc_edit(cx);
                            this.show_toast(name.clone(), ToastTone::Ok, cx);
                        }
                        Err(err) => this.show_toast(err, ToastTone::Err, cx),
                    }
                }
            },
        );
        self._subscriptions.push(sub);
        self.expr_view = Some(view);
        cx.notify();
    }

    fn circuit_port_names(&self) -> (Vec<String>, Vec<String>) {
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        for el in &self.doc.circuit().elements {
            let label = el.attributes.label();
            if label.trim().is_empty() {
                continue;
            }
            match el.element_name.as_str() {
                "In" => inputs.push(label),
                "Out" => outputs.push(label),
                _ => {}
            }
        }
        (inputs, outputs)
    }

    fn open_peripherals(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| PeriphView::new(lang, cx));
        if let Ok(text) = std::fs::read_to_string(Self::peripheral_config_path()) {
            view.update(cx, |v, cx| {
                v.from_config(&text, cx);
            });
        }
        if let Some(sim) = &self.sim {
            let instances = sim.peripherals().to_vec();
            let probes = probe_rows_from_model(sim.model());
            view.update(cx, |v, cx| {
                v.set_instances(instances, cx);
                v.set_probe_rows(probes, cx);
            });
        }
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, v, ev: &PeriphViewEvent, cx| match ev {
                PeriphViewEvent::Close => {
                    this.save_peripheral_config(cx);
                    this.periph_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                PeriphViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                PeriphViewEvent::WindowClosed(_) | PeriphViewEvent::Focused(_) => {}
                PeriphViewEvent::Input(input) => {
                    if let Some(sim) = &mut this.sim {
                        match input {
                            PeripheralInput::RotEncoder { .. }
                            | PeripheralInput::RotEncoderButton { .. } => {
                                let _ = v.read(cx).drive_direct_peripherals(sim.model_mut());
                                sim.advance();
                            }
                            PeripheralInput::Probe {
                                name,
                                value,
                                high_z,
                            } => {
                                let _ = sim.model_mut().set_signal_by_name(name, *value, *high_z);
                                sim.advance();
                            }
                            _ => {
                                sim.advance();
                            }
                        }
                    }
                    this.refresh_canvas_levels(cx);
                    this.refresh_data_views(cx);
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.periph_view = Some(view);
        cx.notify();
    }

    fn open_test_editor(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let circuit = self.doc.circuit().clone();
        let library = self.sim_library.clone();
        let view = cx.new(|cx| TestEditorView::new_with_all_cases(circuit, library, lang, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, v, ev: &TestEditorViewEvent, cx| match ev {
                TestEditorViewEvent::Close => {
                    this.test_editor_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                TestEditorViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                TestEditorViewEvent::Apply(text) => {
                    let selected = v.read(cx).selected_case();
                    let indices = this.testcase_element_indices();
                    if let Some(&idx) = indices.get(selected) {
                        let value = AttrValue::Tagged {
                            tag: "testData".to_string(),
                            attrs: Vec::new(),
                            children: vec![AttrValue::Tagged {
                                tag: "dataString".to_string(),
                                attrs: Vec::new(),
                                children: Vec::new(),
                                text: text.clone(),
                            }],
                            text: String::new(),
                        };
                        let _ = this.doc.set_element_attribute(idx, "Testdata", value);
                        this.after_doc_edit(cx);
                        this.show_toast(t(this.lang, "test_editor.applied"), ToastTone::Ok, cx);
                    }
                }
                TestEditorViewEvent::ApplyCases(cases) => {
                    this.apply_test_editor_cases(cases, cx);
                }
                TestEditorViewEvent::RestoreRow { file: _, row } => {
                    let circuit = this.doc.circuit().clone();
                    let cases = circuit.test_cases();
                    let library = this.sim_library.clone();
                    match restore_row_inputs_for_cases(&circuit, &library, &cases, *row) {
                        Ok(inputs) => this.apply_restore_inputs(&inputs, cx),
                        Err(err) => this.show_toast(err, ToastTone::Err, cx),
                    }
                }
            },
        );
        self._subscriptions.push(sub);
        self.test_editor_view = Some(view);
        cx.notify();
    }

    fn testcase_element_indices(&self) -> Vec<usize> {
        self.doc
            .circuit()
            .elements
            .iter()
            .enumerate()
            .filter(|(_, el)| el.element_name == "Testcase")
            .map(|(i, _)| i)
            .collect()
    }

    fn apply_test_editor_cases(&mut self, cases: &[TestCaseDraft], cx: &mut Context<Self>) {
        let indices = self.testcase_element_indices();
        let existing = indices.len();
        for (i, draft) in cases.iter().enumerate() {
            let attrs = test_case_attributes(draft);
            if let Some(&idx) = indices.get(i) {
                for (key, value) in &attrs {
                    let _ = self.doc.set_element_attribute(idx, key, value.clone());
                }
            } else {
                let pos = (420 + 20 * (i as i64), 220 + 20 * (i as i64));
                let _ = self.doc.try_add_element("Testcase", pos, &attrs);
            }
        }
        if cases.len() < existing {
            let extra: Vec<usize> = indices[cases.len()..].to_vec();
            let _ = self.doc.remove_elements(&extra);
        }
        self.after_doc_edit(cx);
        self.show_toast(t(self.lang, "test_editor.applied"), ToastTone::Ok, cx);
    }

    fn open_test_runner(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let dir = self
            .doc
            .path
            .as_ref()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()));
        let view = cx.new(|cx| match dir {
            Some(dir) => TestRunnerView::new_with_directory(dir, lang, cx),
            None => TestRunnerView::new(lang, cx),
        });
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &TestRunnerViewEvent, cx| match ev {
                TestRunnerViewEvent::Close => {
                    this.test_runner_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                TestRunnerViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                TestRunnerViewEvent::OpenFile(path) => {
                    this.test_runner_view = None;
                    this.pending_open_path = Some(path.clone());
                    cx.notify();
                }
                TestRunnerViewEvent::RestoreRow { file, row } => {
                    let current = this.doc.path.clone();
                    match file {
                        Some(path) if current.as_deref() != Some(path.as_path()) => {
                            this.pending_open_path = Some(path.clone());
                            this.pending_restore_row = Some((path.clone(), *row));
                            cx.notify();
                        }
                        Some(path) => match restore_row_inputs_for_file(path, *row) {
                            Ok(inputs) => this.apply_restore_inputs(&inputs, cx),
                            Err(err) => this.show_toast(err, ToastTone::Err, cx),
                        },
                        None => match restore_row_inputs_for_file(
                            current.as_deref().unwrap_or(Path::new("")),
                            *row,
                        ) {
                            Ok(inputs) => this.apply_restore_inputs(&inputs, cx),
                            Err(err) => this.show_toast(err, ToastTone::Err, cx),
                        },
                    }
                }
            },
        );
        self._subscriptions.push(sub);
        self.test_runner_view = Some(view);
        cx.notify();
    }

    fn open_data_editor(&mut self, cx: &mut Context<Self>) {
        let Some(&idx) = self.selected_elements.first() else {
            self.show_toast(t(self.lang, "data.no_selection"), ToastTone::Info, cx);
            return;
        };
        let Some(el) = self.doc.circuit().elements.get(idx) else {
            return;
        };
        if !is_data_editor_element(&el.element_name) && el.attributes.get("Data").is_none() {
            self.show_toast(t(self.lang, "data.no_selection"), ToastTone::Info, cx);
            return;
        }
        let text = el.attributes.string("Data");
        self.open_data_editor_for(idx, &text, cx);
    }

    fn open_data_editor_for(&mut self, idx: usize, text: &str, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let (bytes, word_size) = data_attr_to_bytes(text);
        let lang = self.lang;
        let title = self
            .doc
            .circuit()
            .elements
            .get(idx)
            .map(|el| format!("{} \u{00b7} {}", t(lang, "data.title"), el.element_name))
            .unwrap_or_else(|| t(lang, "data.title").to_owned());
        let view = cx.new(|cx| DataView::new(title, bytes, word_size, true, lang, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, v, ev: &DataViewEvent, cx| match ev {
                DataViewEvent::Close => {
                    this.data_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                DataViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                DataViewEvent::Apply(bytes) => {
                    let word_size = v.read(cx).word_size();
                    let text = bytes_to_data_attr(bytes, word_size);
                    if let Some(idx) = this.data_target {
                        let _ = this
                            .doc
                            .set_element_attribute(idx, "Data", AttrValue::Text(text));
                        this.after_doc_edit(cx);
                        this.show_toast(t(this.lang, "data.applied"), ToastTone::Ok, cx);
                    }
                    this.data_view = None;
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.data_target = Some(idx);
        self.data_view = Some(view);
        cx.notify();
    }

    fn open_attributes(&mut self, cx: &mut Context<Self>) {
        let Some(&idx) = self.selected_elements.first() else {
            self.show_toast(t(self.lang, "attr.no_selection"), ToastTone::Info, cx);
            return;
        };
        if self.selected_elements.len() != 1 {
            self.show_toast(t(self.lang, "attr.no_selection"), ToastTone::Info, cx);
            return;
        }
        let Some(el) = self.doc.circuit().elements.get(idx) else {
            return;
        };
        let lang = self.lang;
        let title = format!("{} \u{00b7} {}", t(lang, "attr.title"), el.element_name);
        let subtitle = Some(t(lang, "attr.subtitle").to_owned());
        let element_name = el.element_name.clone();
        let mut fields: Vec<AttributeField> = fields_for_element(el);
        if fields.is_empty() {
            fields.push(AttributeField::new(
                "Label",
                "Label",
                AttributeKind::Text { placeholder: None },
                AttributeValue::Text(String::new()),
            ));
        }
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let view = cx.new(|cx| AttrView::new(title, subtitle, fields, lang, cx));
        view.update(cx, |v, cx| v.set_element_name(element_name, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &AttrViewEvent, cx| match ev {
                AttrViewEvent::Close => {
                    this.attr_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                AttrViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                AttrViewEvent::Apply(pairs) => {
                    if let Some(idx) = this.attr_target {
                        apply_pairs(&mut this.doc, idx, pairs);
                        this.after_doc_edit(cx);
                        this.show_toast(t(this.lang, "attr.applied"), ToastTone::Ok, cx);
                    }
                    this.attr_view = None;
                    cx.notify();
                }
                AttrViewEvent::EditData(_field_index, hex) => {
                    this.attr_view = None;
                    if let Some(idx) = this.attr_target {
                        this.open_data_editor_for(idx, hex, cx);
                    }
                }
                AttrViewEvent::Help(name) => {
                    this.attr_view = None;
                    this.open_help_center(cx);
                    if let Some(v) = &this.help_view {
                        v.update(cx, |v, cx| {
                            v.open_element(name, cx);
                        });
                    }
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.attr_target = Some(idx);
        self.attr_view = Some(view);
        cx.notify();
    }

    fn open_plugin_manager(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| PluginView::new(lang, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &PluginViewEvent, cx| match ev {
                PluginViewEvent::Close => {
                    this.plugin_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                PluginViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.plugin_view = Some(view);
        cx.notify();
    }

    fn open_help_center(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| HelpView::new(lang, cx));
        let sub = cx.subscribe(&view, |this: &mut Self, _v, _ev: &HelpViewEvent, cx| {
            this.help_view = None;
            this.refocus_canvas = true;
            cx.notify();
        });
        self._subscriptions.push(sub);
        self.help_view = Some(view);
        cx.notify();
    }

    fn check_update(&mut self, cx: &mut Context<Self>) {
        if self.update_rx.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let checker = UpdateChecker::new(SystemTransport);
            let result = checker.check_now();
            let _ = tx.send(result);
        });
        self.update_rx = Some(rx);
        self.show_toast(t(self.lang, "update.checking"), ToastTone::Info, cx);
    }

    fn poll_update(&mut self, cx: &mut Context<Self>) {
        let Some(rx) = &self.update_rx else {
            return;
        };
        let Ok(result) = rx.try_recv() else {
            return;
        };
        self.update_rx = None;
        let lang = self.lang;
        match result {
            Ok(UpdateStatus::Available { latest, .. }) => {
                let msg = format_placeholders(t(lang, "update.available"), &[&latest.to_string()]);
                self.show_toast(msg, ToastTone::Ok, cx);
            }
            Ok(UpdateStatus::UpToDate { current, .. }) => {
                let msg =
                    format_placeholders(t(lang, "update.up_to_date"), &[&current.to_string()]);
                self.show_toast(msg, ToastTone::Info, cx);
            }
            Err(err) => {
                let detail = if lang == Language::Zh {
                    err.message_zh()
                } else {
                    err.message_en()
                };
                let msg = format_placeholders(t(lang, "update.failed"), &[&detail]);
                self.show_toast(msg, ToastTone::Warn, cx);
            }
        }
    }

    fn toggle_remote(&mut self, cx: &mut Context<Self>) {
        if self.remote_server.is_some() {
            self.remote_server = None;
            self.show_toast(t(self.lang, "remote.stopped"), ToastTone::Info, cx);
            return;
        }
        let config = RemoteConfig {
            enabled: true,
            port: self.config.effective_remote_port(),
            ..RemoteConfig::default()
        };
        let backend = Arc::new(AppRemoteBackend {
            circuit: self.doc.circuit().clone(),
            library: self.sim_library.clone(),
        });
        match RemoteServer::start(&config, backend) {
            Ok(server) => {
                let addr = server.local_addr().to_string();
                self.remote_server = Some(server);
                let msg = format_placeholders(t(self.lang, "remote.started"), &[&addr]);
                self.show_toast(msg, ToastTone::Ok, cx);
            }
            Err(err) => {
                let msg = format_placeholders(t(self.lang, "remote.failed"), &[&err.to_string()]);
                self.show_toast(msg, ToastTone::Err, cx);
            }
        }
    }

    fn open_shortcuts(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let dlg = cx.new(|cx| ShortcutsDialog::new(lang, cx));
        let sub = cx.subscribe(&dlg, |this: &mut Self, _d, _: &ShortcutsDialogEvent, cx| {
            this.shortcuts_dialog = None;
            cx.notify();
        });
        self._subscriptions.push(sub);
        self.shortcuts_dialog = Some(dlg);
        cx.notify();
    }

    fn open_about(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let dlg = cx.new(|cx| AboutDialog::new(lang, cx));
        let sub = cx.subscribe(&dlg, |this: &mut Self, _d, _: &AboutDialogEvent, cx| {
            this.about_dialog = None;
            cx.notify();
        });
        self._subscriptions.push(sub);
        self.about_dialog = Some(dlg);
        cx.notify();
    }

    fn set_theme_choice(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        if self.sim_running() {
            self.show_toast(t(self.lang, "toast.sim_locked"), ToastTone::Info, cx);
            return;
        }
        let target = choice.resolve(self.system_dark);
        audit::log(&format!("theme {choice:?}"));
        self.theme_choice = choice;
        self.config.theme = choice;
        let _ = config::save(&self.config);

        let duration = Duration::from_millis(if cx.reduce_motion() {
            0
        } else {
            Theme::of(cx).motion.slow_ms
        });
        let from = Theme::of(cx).tokens.clone();
        self.theme_fade.begin(&from, target, duration);
        if duration.is_zero() {
            self.theme_fade.finish();
            Theme::set(cx, target);
            self.sync_canvas_palette(cx);
        }
        self.refresh_settings_state(cx);
        let msg = format!(
            "{}: {}",
            t(self.lang, "toast.theme"),
            t(self.lang, theme_key_for(target))
        );
        self.show_toast(msg, ToastTone::Info, cx);
        cx.notify();
    }

    fn sync_canvas_palette(&self, cx: &mut Context<Self>) {
        let t = Theme::of(cx);
        let palette = palette_from_tokens(&t.tokens);
        let ui = t.fonts.ui.clone();
        let mono = t.fonts.mono.clone();
        self.canvas
            .update(cx, |c, cx| c.set_palette(palette, ui, mono, cx));
    }

    fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        self.config.language = lang;
        let _ = config::save(&self.config);
        let label_p = t(lang, "inspector.edit_label");
        let search_p = t(lang, "panel.search_placeholder");
        self.label_input
            .update(cx, |i, cx| i.set_placeholder(label_p, cx));
        self.search_input
            .update(cx, |i, cx| i.set_placeholder(search_p, cx));
        if let Some(d) = &self.palette_dialog {
            d.update(cx, |d, cx| d.set_language(lang, cx));
        }
        if let Some(d) = &self.shortcuts_dialog {
            d.update(cx, |d, cx| d.set_language(lang, cx));
        }
        if let Some(d) = &self.about_dialog {
            d.update(cx, |d, cx| d.set_language(lang, cx));
        }
        if let Some(v) = &self.fsm_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.hdl_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.truth_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.analysis_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.data_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.attr_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.plugin_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.help_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.expr_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.periph_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.test_editor_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.test_runner_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.find_panel {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.shape_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.generic_dialog {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.tutorial_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.export_dialog {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.error_dialog {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.data_table_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.graph_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.stats_view {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        if let Some(v) = &self.prompt_dialog {
            v.update(cx, |v, cx| v.set_language(lang, cx));
        }
        self.canvas.update(cx, |c, cx| c.set_language(lang, cx));
        self.wave_view.update(cx, |v, cx| v.set_language(lang, cx));
        self.refresh_settings_state(cx);
        self.show_toast(t(self.lang, "toast.language"), ToastTone::Info, cx);
        cx.notify();
    }

    fn handle_palette_action(&mut self, action: PaletteAction, cx: &mut Context<Self>) {
        self.palette_dialog = None;
        self.refocus_canvas = true;
        match action {
            PaletteAction::Command(id) => {
                self.pending_palette_command = Some(id);
            }
            PaletteAction::PlaceBuiltin(name) => {
                self.start_place(name.to_string(), cx);
            }
            PaletteAction::PlaceCircuit { element_name, .. } => {
                self.start_place(element_name, cx);
            }
            PaletteAction::OpenRecent(path) => {
                self.pending_open_path = Some(PathBuf::from(path));
            }
        }
        cx.notify();
    }

    fn start_place(&mut self, element_name: String, cx: &mut Context<Self>) {
        if self.sim_running() {
            self.show_toast(t(self.lang, "toast.sim_locked"), ToastTone::Info, cx);
            return;
        }
        self.tool = CanvasTool::Place(element_name.clone());
        self.canvas
            .update(cx, |c, cx| c.set_tool(CanvasTool::Place(element_name), cx));
        cx.notify();
    }

    fn set_tool(&mut self, tool: CanvasTool, cx: &mut Context<Self>) {
        self.tool = tool.clone();
        self.canvas.update(cx, |c, cx| c.set_tool(tool, cx));
        cx.notify();
    }

    fn on_canvas_event(&mut self, ev: &CanvasEvent, cx: &mut Context<Self>) {
        let editing_event = matches!(
            ev,
            CanvasEvent::MoveElements { .. }
                | CanvasEvent::AddWire { .. }
                | CanvasEvent::PlaceAt { .. }
                | CanvasEvent::SplitWire { .. }
                | CanvasEvent::MoveWirePoint { .. }
                | CanvasEvent::MoveWire { .. }
                | CanvasEvent::MergeWires { .. }
                | CanvasEvent::PipetteApply { .. }
                | CanvasEvent::PlaceElement { .. }
                | CanvasEvent::ContextAction(
                    ContextAction::Delete
                        | ContextAction::Rotate
                        | ContextAction::Duplicate
                        | ContextAction::Cut
                        | ContextAction::Paste
                        | ContextAction::Attributes
                )
        );
        if editing_event && self.sim_running() {
            self.show_toast(t(self.lang, "toast.sim_locked"), ToastTone::Info, cx);
            return;
        }
        match ev {
            CanvasEvent::SelectionChanged { elements, wires } => {
                self.selected_elements = elements.clone();
                self.selected_wires = wires.clone();
                self.sync_label_input(cx);
            }
            CanvasEvent::MoveElements {
                indices,
                wires,
                dx,
                dy,
            } => {
                let swapped = if indices.len() == 1 {
                    self.doc
                        .swap_elements_on_overlap(indices[0], *dx, *dy)
                        .unwrap_or(false)
                } else {
                    false
                };
                if swapped
                    || self
                        .doc
                        .move_elements_with_wires(indices, wires, *dx, *dy)
                        .is_ok()
                {
                    if !swapped && self.config.auto_wire {
                        for &idx in indices {
                            let _ = self.doc.auto_wire_placed_element(idx);
                        }
                    }
                    self.after_doc_edit(cx);
                }
            }
            CanvasEvent::AddWire { p1, p2 } => {
                if self.doc.add_wire(*p1, *p2).is_some() {
                    self.after_doc_edit(cx);
                }
            }
            CanvasEvent::ToggleInput(idx) => {
                self.toggle_sim_input(*idx, cx);
            }
            CanvasEvent::ToggleSwitch(idx) => {
                self.toggle_switch_element(*idx, cx);
            }
            CanvasEvent::PlaceAt { x, y } => {
                if let CanvasTool::Place(name) = self.tool.clone() {
                    self.place_element_at(&name, (*x, *y), cx);
                }
            }
            CanvasEvent::CancelMode => {
                self.set_tool(CanvasTool::Select, cx);
            }
            CanvasEvent::SplitWire { wire, point } => {
                if self.doc.split_wire(*wire, *point).is_some() {
                    self.after_doc_edit(cx);
                    self.show_toast(t(self.lang, "toast.wire_split"), ToastTone::Info, cx);
                }
            }
            CanvasEvent::MoveWirePoint { from, to } => {
                if self.doc.move_wire_point(*from, *to).is_ok() {
                    self.after_doc_edit(cx);
                }
            }
            CanvasEvent::MoveWire { wire, dx, dy } => {
                if self.doc.move_wire(*wire, *dx, *dy).is_ok() {
                    self.after_doc_edit(cx);
                }
            }
            CanvasEvent::MergeWires { a, b } => {
                if let Some(keep) = self.doc.merge_wires(*a, *b) {
                    self.selected_wires = vec![keep];
                    let elems = self.selected_elements.clone();
                    self.canvas
                        .update(cx, |c, cx| c.set_selection(elems, vec![keep], cx));
                    self.after_doc_edit(cx);
                    self.show_toast(t(self.lang, "toast.wires_merged"), ToastTone::Info, cx);
                }
            }
            CanvasEvent::PipetteApply { mode, src, dst } => {
                let res = match mode {
                    PipetteMode::Copy => self.doc.copy_element_attributes(*src, *dst),
                    PipetteMode::Replace => self.doc.replace_element_type(*dst, *src),
                };
                if res.is_ok() {
                    self.after_doc_edit(cx);
                    self.show_toast(t(self.lang, "toast.pipette_applied"), ToastTone::Ok, cx);
                }
                self.set_tool(CanvasTool::Select, cx);
            }
            CanvasEvent::PickElement { candidates } => {
                self.open_item_picker(candidates.clone(), cx);
            }
            CanvasEvent::PlaceElement { element_name, x, y } => {
                self.place_element_at(element_name, (*x, *y), cx);
                self.set_tool(CanvasTool::Select, cx);
            }
            CanvasEvent::ContextAction(action) => match action {
                ContextAction::Delete => self.delete_selection(cx),
                ContextAction::Rotate => self.rotate_selection(cx),
                ContextAction::Duplicate => self.duplicate_selection(cx),
                ContextAction::Copy => self.copy_selection(false, cx),
                ContextAction::Cut => self.copy_selection(true, cx),
                ContextAction::Paste => self.paste_clipboard(cx),
                ContextAction::Attributes => self.open_attributes(cx),
            },
        }
        cx.notify();
    }

    fn place_element_at(&mut self, name: &str, pos: (i64, i64), cx: &mut Context<Self>) {
        if self.sim_running() {
            self.show_toast(t(self.lang, "toast.sim_locked"), ToastTone::Info, cx);
            return;
        }
        let labels_owned: Vec<String> = self
            .doc
            .circuit()
            .elements
            .iter()
            .map(|e| e.attributes.label())
            .filter(|s| !s.is_empty())
            .collect();
        let label_refs: Vec<&str> = labels_owned.iter().map(String::as_str).collect();
        let attrs: Vec<(String, AttrValue)> = default_attributes(name, &label_refs)
            .into_iter()
            .map(|(k, v)| (k, default_attr_to_value(&v)))
            .collect();
        let idx = self.doc.add_element(name, pos, &attrs);
        if self.config.auto_wire && idx != usize::MAX {
            let _ = self.doc.auto_wire_placed_element(idx);
        }
        self.selected_elements = vec![idx];
        self.selected_wires.clear();
        self.canvas.update(cx, |c, cx| {
            c.set_selection(vec![idx], Vec::new(), cx);
        });
        self.after_doc_edit(cx);
    }

    fn toggle_sim_input(&mut self, element_index: usize, cx: &mut Context<Self>) {
        if self.circuit_is_empty() {
            return;
        }
        if self.sim.is_none() {
            self.rebuild_sim(cx);
        }
        let Some(sim_index) = self.full_element_to_sim(element_index) else {
            return;
        };
        if let Some(sim) = &mut self.sim
            && let Err(err) = sim.toggle_input(sim_index)
        {
            self.status_note = Some(err);
        }
        self.refresh_canvas_levels(cx);
        self.refresh_data_views(cx);
        cx.notify();
    }

    /// Toggles a `Switch` element's `Closed` attribute and rebuilds the model
    /// while keeping the current input values and running state.
    fn toggle_switch_element(&mut self, idx: usize, cx: &mut Context<Self>) {
        let was_running = self.sim.as_ref().map(|s| s.is_running()).unwrap_or(false);
        let inputs: Vec<(usize, u64)> = self
            .sim
            .as_ref()
            .map(|s| {
                s.input_signals()
                    .into_iter()
                    .map(|(i, _, v, _)| (i, v))
                    .collect()
            })
            .unwrap_or_default();
        if !matches!(self.doc.program_element(idx), Ok(Some(_))) {
            return;
        }
        self.test_rows.clear();
        self.test_summary = None;
        self.test_selected = None;
        self.wave_snapshot_version = 0;
        self.wave_view.update(cx, |v, cx| v.clear(cx));
        let scope = self.sim_scope.clone();
        self.rebuild_sim_scoped(scope, cx);
        if let Some(sim) = &mut self.sim {
            for (i, v) in inputs {
                let _ = sim.set_input(i, v, 0);
            }
            if was_running {
                sim.run();
            }
        }
        let scene = build_scene(self.doc.circuit(), &self.sim_library);
        self.canvas.update(cx, |c, cx| c.set_scene(scene, cx));
        self.refresh_canvas_levels(cx);
        self.sync_lock_from_doc(cx);
        self.last_sim_tick = Instant::now();
        cx.notify();
    }

    fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        let frag = clipboard::paste_fragment().or_else(|| self.clipboard.clone());
        if let Some(frag) = frag {
            let indices = if self.config.rename_tunnels {
                self.doc.paste_renaming_labels(&frag, (20, 20))
            } else {
                self.doc.paste(&frag, (20, 20))
            };
            self.selected_elements = indices.clone();
            self.selected_wires.clear();
            self.canvas.update(cx, |c, cx| {
                c.set_selection(indices, Vec::new(), cx);
            });
            self.after_doc_edit(cx);
            self.show_toast(t(self.lang, "toast.pasted"), ToastTone::Ok, cx);
        } else {
            self.show_toast(t(self.lang, "toast.clipboard_empty"), ToastTone::Warn, cx);
        }
    }

    fn duplicate_selection(&mut self, cx: &mut Context<Self>) {
        if !self.selected_elements.is_empty() {
            let indices = self.doc.duplicate(&self.selected_elements);
            self.selected_elements = indices.clone();
            self.canvas.update(cx, |c, cx| {
                c.set_selection(indices, Vec::new(), cx);
            });
            self.after_doc_edit(cx);
        }
    }

    fn delete_selection(&mut self, cx: &mut Context<Self>) {
        if self.selected_wires.is_empty() && self.selected_elements.is_empty() {
            if let Some(hit) = self.canvas.read(cx).hover_hit() {
                match hit {
                    Hit::Element(i) | Hit::Pin { element: i, .. } => {
                        if self.doc.remove_elements(&[i]).is_ok() {
                            self.after_doc_edit(cx);
                            self.show_toast(t(self.lang, "toast.deleted"), ToastTone::Info, cx);
                        }
                    }
                    Hit::Wire(w) => {
                        if self.doc.remove_wires(&[w]).is_ok() {
                            self.after_doc_edit(cx);
                            self.show_toast(t(self.lang, "toast.deleted"), ToastTone::Info, cx);
                        }
                    }
                }
            }
            return;
        }
        if !self.selected_wires.is_empty() {
            let _ = self.doc.remove_wires(&self.selected_wires);
        }
        if !self.selected_elements.is_empty() {
            let _ = self.doc.remove_elements(&self.selected_elements);
        }
        self.selected_elements.clear();
        self.selected_wires.clear();
        self.canvas
            .update(cx, |c, cx| c.set_selection(Vec::new(), Vec::new(), cx));
        self.after_doc_edit(cx);
        self.show_toast(t(self.lang, "toast.deleted"), ToastTone::Info, cx);
    }

    fn copy_selection(&mut self, cut: bool, cx: &mut Context<Self>) {
        if self.selected_elements.is_empty() {
            self.show_toast(t(self.lang, "toast.clipboard_empty"), ToastTone::Warn, cx);
            return;
        }
        let frag = self.doc.copy_selection(&self.selected_elements);
        let _ = clipboard::copy_fragment(&frag);
        self.clipboard = Some(frag);
        if cut {
            let _ = self.doc.remove_elements(&self.selected_elements);
            self.selected_elements.clear();
            self.after_doc_edit(cx);
        }
        self.show_toast(t(self.lang, "toast.copied"), ToastTone::Ok, cx);
    }

    fn rotate_selection(&mut self, cx: &mut Context<Self>) {
        let indices = self.selected_elements.clone();
        if self.doc.rotate_elements(&indices).is_ok() {
            self.after_doc_edit(cx);
        }
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let modifiers = ks.modifiers;
        let ctrl = modifiers.control || modifiers.platform;

        if key == "escape" && self.confirm_close {
            cx.stop_propagation();
            self.confirm_close = false;
            self.pending_close = None;
            cx.notify();
            return;
        }
        if key == "escape" && self.demo_mode {
            cx.stop_propagation();
            self.demo_mode = false;
            cx.notify();
            return;
        }
        if key == "escape" && self.any_overlay_open() {
            cx.stop_propagation();
            self.close_overlays(window, cx);
            return;
        }
        if self.any_overlay_open() {
            return;
        }
        if key == "escape" && (self.open_menu.is_some() || self.toolchain_open) {
            cx.stop_propagation();
            self.open_menu = None;
            self.toolchain_open = false;
            cx.notify();
            return;
        }
        if self.open_menu.is_some() || self.toolchain_open {
            return;
        }
        if key == "escape" && self.find_panel.is_some() {
            cx.stop_propagation();
            audit::log("find_close");
            self.find_panel = None;
            self.refocus_canvas = true;
            self.canvas.update(cx, |c, cx| c.clear_highlights(cx));
            cx.notify();
            return;
        }

        let input_focused = self.label_input.read(cx).is_focused(window)
            || self.search_input.read(cx).is_focused(window)
            || self
                .find_panel
                .as_ref()
                .is_some_and(|v| v.read(cx).is_input_focused(window, cx));
        let focus = if input_focused {
            FocusContext::TextInput
        } else {
            FocusContext::Canvas
        };

        if key == "space" && !ctrl && focus == FocusContext::Canvas {
            cx.stop_propagation();
            self.toggle_sim_run(cx);
            return;
        }
        if focus == FocusContext::Canvas
            && !ctrl
            && !modifiers.alt
            && key == "l"
            && let Some(name) = self.canvas.read(cx).last_placed().map(str::to_string)
        {
            cx.stop_propagation();
            self.start_place(name, cx);
            return;
        }
        if focus == FocusContext::Canvas && !ctrl && !modifiers.alt {
            let (dx, dy) = match key {
                "left" => (-20, 0),
                "right" => (20, 0),
                "up" => (0, -20),
                "down" => (0, 20),
                _ => (0, 0),
            };
            if (dx != 0 || dy != 0) && !self.selected_elements.is_empty() {
                cx.stop_propagation();
                if self
                    .doc
                    .move_elements(&self.selected_elements, dx, dy)
                    .is_ok()
                {
                    self.after_doc_edit(cx);
                }
                return;
            }
        }

        if focus == FocusContext::Canvas
            && !modifiers.alt
            && !modifiers.shift
            && let Some(slot) = favorite_slot(key)
        {
            cx.stop_propagation();
            if ctrl {
                self.save_favorite(slot, cx);
            } else {
                self.restore_favorite(slot, cx);
            }
            return;
        }

        if let Some(cmd) = shortcut_command(key, ctrl, modifiers.shift, modifiers.alt, focus) {
            cx.stop_propagation();
            self.execute_command(cmd, window, cx);
        }
    }

    fn toggle_sim_run(&mut self, cx: &mut Context<Self>) {
        let running = self
            .sim
            .as_ref()
            .map(|s| s.is_running() || s.is_real_time_running())
            .unwrap_or(false);
        if running {
            self.stop_simulation(cx);
        } else {
            self.start_simulation(cx);
        }
    }

    fn execute_command(&mut self, cmd: CommandId, window: &mut Window, cx: &mut Context<Self>) {
        audit::log(&format!("cmd {cmd:?}"));
        self.open_menu = None;
        if self.command_disabled(cmd) {
            self.show_toast(t(self.lang, "toast.sim_locked"), ToastTone::Info, cx);
            return;
        }
        use CommandId as C;
        match cmd {
            C::New => {
                if self.ensure_saved(window, cx) {
                    self.doc = SchematicDocument::new_empty();
                    self.selected_elements.clear();
                    self.selected_wires.clear();
                    self.sim_library = build_sim_library(None, &self.extra_lib_dirs);
                    self.library_circuits = scan_library_dirs(&library_dirs_with_extra(
                        None,
                        self.config.library_path_buf().as_deref(),
                    ));
                    self.after_doc_edit(cx);
                    self.canvas.update(cx, |c, cx| c.reset_zoom(cx));
                }
            }
            C::Open => {
                if self.ensure_saved(window, cx)
                    && let Some(path) = pick_dig_file(t(self.lang, "dialog.open_dig"), false)
                {
                    self.open_document_path(&path, window, cx);
                }
            }
            C::Save => self.save_document(false, window, cx),
            C::SaveAs => self.save_document(true, window, cx),
            C::Close => {
                if self.ensure_saved(window, cx) {
                    self.doc = SchematicDocument::new_empty();
                    self.selected_elements.clear();
                    self.selected_wires.clear();
                    self.after_doc_edit(cx);
                }
            }
            C::Exit => {
                if self.allow_close || !self.doc.dirty {
                    cx.quit();
                } else {
                    self.pending_close = Some(PendingClose::Quit);
                    self.confirm_close = true;
                }
            }
            C::Undo => {
                if let Some(v) = &self.fsm_view {
                    v.update(cx, |v, cx| v.undo(cx));
                } else if self.doc.undo() {
                    self.after_doc_edit(cx);
                    self.show_toast(t(self.lang, "toast.undo"), ToastTone::Info, cx);
                }
            }
            C::Redo => {
                if let Some(v) = &self.fsm_view {
                    v.update(cx, |v, cx| v.redo(cx));
                } else if self.doc.redo() {
                    self.after_doc_edit(cx);
                    self.show_toast(t(self.lang, "toast.redo"), ToastTone::Info, cx);
                }
            }
            C::Cut => self.copy_selection(true, cx),
            C::Copy => self.copy_selection(false, cx),
            C::Paste => self.paste_clipboard(cx),
            C::Duplicate => self.duplicate_selection(cx),
            C::Delete => self.delete_selection(cx),
            C::SelectAll => {
                let elems: Vec<usize> = (0..self.doc.circuit().elements.len()).collect();
                let wires: Vec<usize> = (0..self.doc.circuit().wires.len()).collect();
                self.selected_elements = elems.clone();
                self.selected_wires = wires.clone();
                self.canvas.update(cx, |c, cx| {
                    c.set_selection(elems, wires, cx);
                });
                self.sync_label_input(cx);
            }
            C::Find => self.open_find_panel(window, cx),
            C::ZoomIn => self.canvas.update(cx, |c, cx| c.zoom_in(cx)),
            C::ZoomOut => self.canvas.update(cx, |c, cx| c.zoom_out(cx)),
            C::Fit => self.canvas.update(cx, |c, cx| c.fit(cx)),
            C::ResetZoom => self.canvas.update(cx, |c, cx| c.reset_zoom(cx)),
            C::ShowGrid => {
                self.config.show_grid = !self.config.show_grid;
                let _ = config::save(&self.config);
                self.apply_canvas_grid(cx);
            }
            C::ToggleLeftPanel => {
                self.left_visible = !self.left_visible;
                self.config.left_panel = self.left_visible;
                let _ = config::save(&self.config);
            }
            C::ToggleRightPanel => {
                self.right_visible = !self.right_visible;
                self.config.right_panel = self.right_visible;
                let _ = config::save(&self.config);
            }
            C::ViewSchematic => {
                self.view_mode = ViewMode::Schematic;
                audit::log("view schematic");
            }
            C::ViewWaveform => {
                self.view_mode = ViewMode::Waveform;
                audit::log("view waveform");
            }
            C::ViewTests => {
                self.view_mode = ViewMode::Tests;
                audit::log("view tests");
                if self.test_rows.is_empty() {
                    self.run_tests(cx);
                }
            }
            C::ToolSelect => self.set_tool(CanvasTool::Select, cx),
            C::ToolWire => self.set_tool(CanvasTool::Wire, cx),
            C::ToolLabel => {
                self.left_visible = true;
                let h = self.search_input.read(cx).focus_handle(cx);
                window.focus(&h, cx);
            }
            C::PipetteCopy => self.set_tool(CanvasTool::Pipette(PipetteMode::Copy), cx),
            C::PipetteReplace => self.set_tool(CanvasTool::Pipette(PipetteMode::Replace), cx),
            C::WireModeRect => {
                self.set_tool(CanvasTool::Wire, cx);
                self.canvas
                    .update(cx, |c, cx| c.set_wire_mode(WireMode::Rect, cx));
            }
            C::WireModeDiag => {
                self.set_tool(CanvasTool::Wire, cx);
                self.canvas
                    .update(cx, |c, cx| c.set_wire_mode(WireMode::Diag, cx));
            }
            C::Rotate => self.rotate_selection(cx),
            C::FlipWire => {
                let flipped = self.canvas.update(cx, |c, cx| c.flip_wire_corner(cx));
                if !flipped
                    && let Some(&wi) = self.selected_wires.first()
                    && let Some(w) = self.doc.circuit().wires.get(wi).copied()
                {
                    let _ = self.doc.update_wire_endpoints(wi, w.p2, w.p1);
                    self.after_doc_edit(cx);
                }
            }
            C::SplitWire => {
                if let Some(&wi) = self.selected_wires.first()
                    && let Some(w) = self.doc.circuit().wires.get(wi).copied()
                {
                    let mid = ((w.p1.0 + w.p2.0) / 2, (w.p1.1 + w.p2.1) / 2);
                    if self.doc.split_wire(wi, mid).is_some() {
                        self.after_doc_edit(cx);
                    }
                }
            }
            C::PlaceTunnel => self.start_place("Tunnel".to_string(), cx),
            C::ProgramElement => {
                let mut changed = 0;
                for &idx in &self.selected_elements {
                    if let Ok(Some(_)) = self.doc.program_element(idx) {
                        changed += 1;
                    }
                }
                if changed > 0 {
                    self.after_doc_edit(cx);
                    self.show_toast(t(self.lang, "toast.programmed"), ToastTone::Info, cx);
                }
            }
            C::RestoreFuses => match self.doc.restore_all_fuses() {
                Ok(count) => {
                    if count > 0 {
                        self.after_doc_edit(cx);
                    }
                    let msg = format_placeholders(
                        t(self.lang, "toast.fuses_restored"),
                        &[&count.to_string()],
                    );
                    self.show_toast(msg, ToastTone::Info, cx);
                }
                Err(err) => self.show_toast(err, ToastTone::Warn, cx),
            },
            C::InsertAsNew => {
                if let Some(text) = clipboard::paste_text()
                    && digital_rs::document::parse_clipboard_circuit(&text).is_ok()
                {
                    let xml = text.clone();
                    let extra = self.extra_lib_dirs.clone();
                    let bounds = clamped_window_bounds(cx, 1440.0, 900.0);
                    cx.open_window(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(bounds)),
                            titlebar: Some(TitlebarOptions {
                                title: Some("Digital-RS".into()),
                                appears_transparent: true,
                                traffic_light_position: None,
                            }),
                            window_min_size: Some(size(px(1080.), px(680.))),
                            ..Default::default()
                        },
                        move |window, cx| {
                            let xml = xml.clone();
                            let extra = extra.clone();
                            cx.new(|cx| {
                                let mut shell = Shell::new(None, extra, false, window, cx);
                                if let Ok(doc) = SchematicDocument::from_xml(&xml) {
                                    shell.doc = doc;
                                    shell.after_doc_edit(cx);
                                }
                                shell
                            })
                        },
                    )
                    .detach_and_log_err(cx);
                    self.show_toast(t(self.lang, "toast.pasted_new_window"), ToastTone::Ok, cx);
                } else {
                    self.show_toast(t(self.lang, "toast.clipboard_empty"), ToastTone::Warn, cx);
                }
            }
            C::CircuitProps => self.open_circuit_props(cx),
            C::AtfExport => self.open_atf_export(cx),
            C::Run => {
                if !self.circuit_is_empty()
                    && self.fsm_view.is_none()
                    && let Some(label) = FsmView::probe_label_from_circuit(self.doc.circuit())
                {
                    self.open_fsm_from_probe(&label, cx);
                }
                self.start_simulation(cx);
            }
            C::Stop => self.stop_simulation(cx),
            C::Step => {
                if self.circuit_is_empty() {
                    return;
                }
                if self.sim.is_none() {
                    self.rebuild_sim(cx);
                }
                if let Some(s) = &mut self.sim {
                    s.micro_step();
                }
                self.refresh_canvas_levels(cx);
                self.refresh_data_views(cx);
            }
            C::ClockStep => {
                if self.circuit_is_empty() {
                    return;
                }
                if self.sim.is_none() {
                    self.rebuild_sim(cx);
                }
                if let Some(s) = &mut self.sim {
                    s.clock_step();
                }
                self.refresh_canvas_levels(cx);
                self.refresh_data_views(cx);
            }
            C::ResetSim => {
                if self.circuit_is_empty() {
                    return;
                }
                if let Some(s) = &mut self.sim {
                    let _ = s.reset();
                } else {
                    self.rebuild_sim(cx);
                }
                self.clear_fsm_running(cx);
                if let Some(v) = &self.periph_view {
                    v.update(cx, |v, cx| v.on_simulation_stopped(cx));
                }
                self.refresh_canvas_levels(cx);
                self.refresh_data_views(cx);
            }
            C::RunToBreak => self.run_to_break(false, cx),
            C::RunMicro => {
                if self.circuit_is_empty() {
                    return;
                }
                if self.sim.is_none() {
                    self.rebuild_sim(cx);
                }
                if let Some(s) = &mut self.sim {
                    s.run_micro();
                    self.show_toast(t(self.lang, "toast.sim_started"), ToastTone::Ok, cx);
                }
                self.last_sim_tick = Instant::now();
            }
            C::FastForward => self.run_to_break(true, cx),
            C::ToggleBreakpoint => self.toggle_breakpoint(cx),
            C::DataTable => self.open_data_table(cx),
            C::DataGraph => self.open_graph_view(cx),
            C::Export => self.open_export_dialog(cx),
            C::ImportSvg => self.import_svg(cx),
            C::Statistics => self.open_stats_view(cx),
            C::NumberingWizard => self.apply_numbering(cx),
            C::LabelPins => self.apply_label_pins(cx),
            C::AddPrefix => self.open_prompt(PromptAction::AddPrefix, "dialog.prefix", "", cx),
            C::RemovePrefix => self.apply_remove_prefix(cx),
            C::RemovePinNumbers => self.apply_remove_pin_numbers(cx),
            C::OrderMeasurements => self.open_peripherals(cx),
            C::CommandPalette => self.open_palette(cx),
            C::Settings => self.open_settings(cx),
            C::Shortcuts => self.open_shortcuts(cx),
            C::About => self.open_about(cx),
            C::SwitchLanguage => {
                let next = self.lang.toggled();
                self.set_language(next, cx);
            }
            C::FsmEditor => self.open_fsm_editor(cx),
            C::HdlExport => self.open_hdl_export(cx),
            C::Toolchain => self.pick_toolchain_config(cx),
            C::TruthTable => self.open_truth_table(cx),
            C::Analysis => self.open_analysis_view(None, cx),
            C::DataEditor => self.open_data_editor(cx),
            C::Attributes => self.open_attributes(cx),
            C::PluginManager => self.open_plugin_manager(cx),
            C::HelpCenter => self.open_help_center(cx),
            C::CheckUpdate => self.check_update(cx),
            C::RemoteControl => self.toggle_remote(cx),
            C::NewWindow => self.open_new_window(cx),
            C::DemoMode => {
                self.demo_mode = !self.demo_mode;
                cx.notify();
            }
            C::RunTests => {
                self.view_mode = ViewMode::Tests;
                self.run_tests(cx);
            }
            C::ExpressionDialog => self.open_expr_dialog(cx),
            C::Peripherals => self.open_peripherals(cx),
            C::TestEditor => self.open_test_editor(cx),
            C::TestRunner => self.open_test_runner(cx),
            C::ToggleLock => self.toggle_lock(cx),
            C::CustomShape => self.open_custom_shape_editor(window, cx),
            C::GenericArgs => self.open_generic_dialog(window, cx),
            C::Tutorial => self.open_tutorial(window, cx),
            C::ThemeSystem => self.set_theme_choice(ThemeChoice::System, cx),
            C::ThemeClearLight => self.set_theme_choice(ThemeChoice::ClearLight, cx),
            C::ThemeClearDark => self.set_theme_choice(ThemeChoice::ClearDark, cx),
            C::ThemeFrostLight => self.set_theme_choice(ThemeChoice::FrostLight, cx),
            C::ThemeFrostDark => self.set_theme_choice(ThemeChoice::FrostDark, cx),
            C::ThemeInkline => self.set_theme_choice(ThemeChoice::Inkline, cx),
            C::ThemeGraphite => self.set_theme_choice(ThemeChoice::Graphite, cx),
            C::ThemeBlueprint => self.set_theme_choice(ThemeChoice::Blueprint, cx),
            C::ThemePhosphor => self.set_theme_choice(ThemeChoice::Phosphor, cx),
        }
        cx.notify();
    }

    fn open_export_dialog(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let circuit_path = self.doc.path.clone();
        let dlg = cx.new(|cx| ExportDialog::new(lang, circuit_path, cx));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &ExportDialogEvent, cx| match ev {
                ExportDialogEvent::Close => {
                    this.export_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                ExportDialogEvent::Export { kind, path, scale } => {
                    let request = ExportRequest {
                        kind: *kind,
                        path: path.clone(),
                        scale: *scale,
                    };
                    match run_export(
                        &request,
                        this.doc.circuit(),
                        &this.sim_library,
                        this.doc.path.as_deref(),
                    ) {
                        Ok(()) => {
                            this.export_dialog = None;
                            this.show_toast(t(this.lang, "export.done"), ToastTone::Ok, cx);
                        }
                        Err(err) => {
                            this.show_toast(err.message(this.lang), ToastTone::Err, cx);
                        }
                    }
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.export_dialog = Some(dlg);
        self.focus_overlay = true;
        cx.notify();
    }

    fn open_error_dialog(
        &mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        details: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let dlg = cx.new(|cx| ErrorDialog::new(lang, title, message, details, cx));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &ErrorDialogEvent, cx| match ev {
                ErrorDialogEvent::Close => {
                    this.error_dialog = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                ErrorDialogEvent::Copied => {
                    this.show_toast(t(this.lang, "toast.copied"), ToastTone::Ok, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.error_dialog = Some(dlg);
        self.focus_overlay = true;
        cx.notify();
    }

    fn open_data_table(&mut self, cx: &mut Context<Self>) {
        if self.sim.is_none() {
            self.rebuild_sim(cx);
        }
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| DataTableView::new(lang, cx));
        if let Some(sim) = &self.sim {
            let table = sim.measurement_table().clone();
            let cols = sim.measurement_columns_info();
            let mode = sim.measurement_mode();
            view.update(cx, |v, cx| v.set_table(table, cols, mode, cx));
        }
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &DataTableViewEvent, cx| match ev {
                DataTableViewEvent::Close => {
                    this.data_table_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                DataTableViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                DataTableViewEvent::ModeChanged(mode) => {
                    if let Some(s) = &mut this.sim {
                        s.set_measurement_mode(*mode);
                    }
                    this.refresh_data_views(cx);
                }
                DataTableViewEvent::OrderChanged(order) => {
                    this.measurement_ordering = order.clone();
                    if let Some(s) = &mut this.sim {
                        s.apply_measurement_ordering(order);
                    }
                    this.refresh_data_views(cx);
                }
                DataTableViewEvent::Clear => {
                    if let Some(s) = &mut this.sim {
                        s.clear_measurement();
                    }
                    this.refresh_data_views(cx);
                    this.show_toast(
                        t(this.lang, "toast.measurement_cleared"),
                        ToastTone::Info,
                        cx,
                    );
                }
            },
        );
        self._subscriptions.push(sub);
        self.data_table_view = Some(view);
        self.focus_overlay = true;
        cx.notify();
    }

    fn refresh_data_views(&mut self, cx: &mut Context<Self>) {
        let Some(sim) = &self.sim else {
            return;
        };
        let table = sim.measurement_table().clone();
        let cols = sim.measurement_columns_info();
        let mode = sim.measurement_mode();
        if let Some(v) = &self.data_table_view {
            v.update(cx, |v, cx| {
                v.set_table(table.clone(), cols.clone(), mode, cx);
            });
        }
        if let Some(v) = &self.graph_view {
            v.update(cx, |v, cx| v.set_table(&table, &cols, cx));
        }
    }

    fn open_graph_view(&mut self, cx: &mut Context<Self>) {
        if self.sim.is_none() {
            self.rebuild_sim(cx);
        }
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let view = cx.new(|cx| GraphView::new(lang, cx));
        if let Some(sim) = &self.sim {
            let table = sim.measurement_table().clone();
            let cols = sim.measurement_columns_info();
            view.update(cx, |v, cx| v.set_table(&table, &cols, cx));
        }
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &GraphViewEvent, cx| match ev {
                GraphViewEvent::Close => {
                    this.graph_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                GraphViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.graph_view = Some(view);
        self.focus_overlay = true;
        cx.notify();
    }

    fn open_stats_view(&mut self, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let circuit = self.doc.circuit().clone();
        let library = self.sim_library.clone();
        let view = cx.new(|cx| StatsView::from_circuit(circuit, library, lang, cx));
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &StatsViewEvent, cx| match ev {
                StatsViewEvent::Close => {
                    this.stats_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                StatsViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
            },
        );
        self._subscriptions.push(sub);
        self.stats_view = Some(view);
        self.focus_overlay = true;
        cx.notify();
    }

    fn open_prompt(
        &mut self,
        action: PromptAction,
        title_key: &'static str,
        initial: &str,
        cx: &mut Context<Self>,
    ) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let dlg = cx.new(|cx| TextPromptDialog::new(lang, title_key, initial, cx));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &TextPromptDialogEvent, cx| match ev {
                TextPromptDialogEvent::Close => {
                    this.prompt_dialog = None;
                    this.prompt_action = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                TextPromptDialogEvent::Submit(text) => {
                    let value = text.clone();
                    let action = this.prompt_action.take();
                    this.prompt_dialog = None;
                    this.refocus_canvas = true;
                    if let Some(action) = action {
                        this.apply_prompt(action, &value, cx);
                    }
                    cx.notify();
                }
            },
        );
        self._subscriptions.push(sub);
        self.prompt_dialog = Some(dlg);
        self.prompt_action = Some(action);
        self.focus_overlay = true;
        cx.notify();
    }

    fn apply_prompt(&mut self, action: PromptAction, value: &str, cx: &mut Context<Self>) {
        match action {
            PromptAction::AddPrefix => {
                let prefix = value.trim();
                if prefix.is_empty() {
                    return;
                }
                let circuit = self.doc.circuit().clone();
                let changes = numbering::add_prefix(&circuit, &self.selected_elements, prefix);
                self.apply_numbering_changes(changes, "toast.prefix_added", cx);
            }
        }
    }

    fn apply_numbering_changes(
        &mut self,
        changes: Vec<numbering::NumberingChange>,
        toast_key: &'static str,
        cx: &mut Context<Self>,
    ) {
        if changes.is_empty() {
            self.show_toast(t(self.lang, "toast.no_selection"), ToastTone::Info, cx);
            return;
        }
        let count = numbering::apply_changes(&mut self.doc, &changes).unwrap_or(0);
        self.after_doc_edit(cx);
        let msg = format!("{} ({count})", t(self.lang, toast_key));
        self.show_toast(msg, ToastTone::Ok, cx);
    }

    fn apply_numbering(&mut self, cx: &mut Context<Self>) {
        let selection = self.selected_elements.clone();
        if selection.is_empty() {
            self.show_toast(t(self.lang, "toast.no_selection"), ToastTone::Info, cx);
            return;
        }
        let circuit = self.doc.circuit().clone();
        let mut wizard = NumberingWizard::new(NumberingOptions::default());
        wizard.start();
        let changes = wizard.apply_selection(&circuit, &selection);
        self.apply_numbering_changes(changes, "toast.numbering_applied", cx);
    }

    fn apply_label_pins(&mut self, cx: &mut Context<Self>) {
        let circuit = self.doc.circuit().clone();
        let changes = numbering::label_pins(&circuit);
        self.apply_numbering_changes(changes, "toast.pins_labeled", cx);
    }

    fn apply_remove_prefix(&mut self, cx: &mut Context<Self>) {
        let circuit = self.doc.circuit().clone();
        let changes = numbering::remove_prefix(&circuit, &self.selected_elements);
        self.apply_numbering_changes(changes, "toast.prefix_removed", cx);
    }

    fn apply_remove_pin_numbers(&mut self, cx: &mut Context<Self>) {
        let circuit = self.doc.circuit().clone();
        let changes = numbering::remove_pin_numbers(&circuit);
        self.apply_numbering_changes(changes, "toast.pin_numbers_removed", cx);
    }

    fn import_svg(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("SVG", &["svg"])
            .pick_file()
        else {
            return;
        };
        match digital_formats::import_svg_file(&path) {
            Ok(shape) => {
                let data = digital_rs::shape_view::CustomShapeData::from_svg_shape(&shape);
                let _ = self
                    .doc
                    .set_circuit_attribute(CUSTOM_SHAPE_KEY, data.to_attr());
                let _ = self
                    .doc
                    .set_circuit_attribute(SHAPE_TYPE_KEY, shape_type_attr());
                self.after_doc_edit(cx);
                self.show_toast(t(self.lang, "toast.imported_svg"), ToastTone::Ok, cx);
            }
            Err(err) => {
                let title = t(self.lang, "error.open_failed").to_owned();
                self.open_error_dialog(title, err.message.clone(), Some(err.message), cx);
            }
        }
    }

    fn run_to_break(&mut self, fast: bool, cx: &mut Context<Self>) {
        if self.circuit_is_empty() {
            self.show_toast(t(self.lang, "toast.sim_empty"), ToastTone::Info, cx);
            return;
        }
        if self.sim.is_none() {
            self.rebuild_sim(cx);
        }
        let outcome = match &mut self.sim {
            Some(s) => {
                if fast {
                    s.fast_forward()
                } else {
                    s.run_to_break()
                }
            }
            None => RunToBreakOutcome::Error(t(self.lang, "error.sim_failed").to_owned()),
        };
        let (msg, tone) = match outcome {
            RunToBreakOutcome::Break(info) => {
                if info.timeout {
                    (
                        t(self.lang, "toast.run_to_break_timeout").to_owned(),
                        ToastTone::Warn,
                    )
                } else {
                    let label = info.label().unwrap_or("Break");
                    let steps = info.steps().to_string();
                    (
                        format!(
                            "{}: {} ({})",
                            t(self.lang, "toast.run_to_break_done"),
                            label,
                            steps
                        ),
                        ToastTone::Ok,
                    )
                }
            }
            RunToBreakOutcome::Stable => (
                t(self.lang, "toast.run_to_break_stable").to_owned(),
                ToastTone::Info,
            ),
            RunToBreakOutcome::Error(err) => (err, ToastTone::Err),
            RunToBreakOutcome::NoClock => {
                (t(self.lang, "toast.no_clock").to_owned(), ToastTone::Warn)
            }
        };
        self.refresh_canvas_levels(cx);
        self.refresh_data_views(cx);
        self.show_toast(msg, tone, cx);
    }

    fn toggle_breakpoint(&mut self, cx: &mut Context<Self>) {
        let Some(&idx) = self.selected_elements.first() else {
            self.show_toast(t(self.lang, "toast.no_selection"), ToastTone::Info, cx);
            return;
        };
        if self.sim.is_none() {
            self.rebuild_sim(cx);
        }
        let set = self
            .sim
            .as_mut()
            .map(|s| s.toggle_breakpoint(idx))
            .unwrap_or(false);
        let key = if set {
            "toast.breakpoint_set"
        } else {
            "toast.breakpoint_cleared"
        };
        self.show_toast(t(self.lang, key), ToastTone::Info, cx);
    }

    fn install_fsm_view(&mut self, view: Entity<FsmView>, cx: &mut Context<Self>) {
        let sub = cx.subscribe(
            &view,
            |this: &mut Self, _v, ev: &FsmViewEvent, cx| match ev {
                FsmViewEvent::Close => {
                    this.fsm_view = None;
                    this.refocus_canvas = true;
                    cx.notify();
                }
                FsmViewEvent::Toast(msg) => {
                    this.show_toast(msg.clone(), ToastTone::Info, cx);
                }
                FsmViewEvent::TransitionTable(tt) => {
                    let table = fsm_table_to_analysis(tt);
                    this.open_truth_table_with(Some(table), cx);
                }
                FsmViewEvent::OpenOptimizer(fsm) => {
                    this.open_optimizer_dialog((**fsm).clone(), cx);
                }
                FsmViewEvent::CounterCircuit(xml) => match SchematicDocument::from_xml(xml) {
                    Ok(doc) => {
                        this.doc = doc;
                        this.selected_elements.clear();
                        this.selected_wires.clear();
                        this.after_doc_edit(cx);
                        this.show_toast(t(this.lang, "fsm.counter_ready"), ToastTone::Ok, cx);
                    }
                    Err(err) => {
                        this.show_toast(err, ToastTone::Err, cx);
                    }
                },
            },
        );
        self._subscriptions.push(sub);
        let experimental = self.config.experimental_mode;
        view.update(cx, |v, cx| v.set_experimental(experimental, cx));
        self.fsm_view = Some(view);
        self.focus_overlay = true;
        cx.notify();
    }

    fn open_fsm_from_probe(&mut self, label: &str, cx: &mut Context<Self>) {
        self.overlay_seq = self.overlay_seq.wrapping_add(1);
        let lang = self.lang;
        let base = self.doc.path.clone();
        let mut err: Option<String> = None;
        let view = cx.new(
            |cx| match FsmView::from_probe(label, base.as_deref(), lang, cx) {
                Ok(v) => v,
                Err(e) => {
                    err = Some(e);
                    FsmView::new(lang, cx)
                }
            },
        );
        if let Some(e) = err {
            self.show_toast(e, ToastTone::Warn, cx);
        }
        self.install_fsm_view(view, cx);
    }

    fn clear_fsm_running(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = &self.fsm_view {
            v.update(cx, |v, cx| v.clear_running(cx));
        }
    }

    fn sync_fsm_running(&mut self, cx: &mut Context<Self>) {
        let Some(v) = &self.fsm_view else {
            return;
        };
        let name = v.read(cx).state_signal_name();
        let value = self.sim.as_ref().and_then(|s| {
            s.model()
                .signals
                .iter()
                .find(|sig| sig.name == name)
                .map(|sig| sig.value as i32)
        });
        match value {
            Some(val) => v.update(cx, |v, cx| v.set_running_value(val, cx)),
            None => v.update(cx, |v, cx| v.clear_running(cx)),
        }
    }

    fn apply_restore_inputs(&mut self, inputs: &[RestoreInput], cx: &mut Context<Self>) {
        if self.sim.is_none() {
            self.rebuild_sim(cx);
        }
        if let Some(sim) = &mut self.sim {
            let model = sim.model_mut();
            for input in inputs {
                if input.clock {
                    if let Some(id) = model.signals.iter().position(|sig| sig.name == input.name) {
                        let _ = model.drive(id, input.value, input.high_z);
                    }
                } else {
                    let _ = model.set_signal_by_name(&input.name, input.value, input.high_z);
                }
            }
            sim.advance();
        }
        self.refresh_canvas_levels(cx);
        self.refresh_data_views(cx);
        self.show_toast(t(self.lang, "toast.restored_row"), ToastTone::Ok, cx);
    }

    fn reload_toolchain(&mut self, cx: &mut Context<Self>) {
        let ghdl = self.config.ghdl_path.trim();
        let iverilog = self.config.iverilog_path.trim();
        digital_hdl::set_tool_paths(
            (!ghdl.is_empty()).then(|| PathBuf::from(ghdl)),
            (!iverilog.is_empty()).then(|| PathBuf::from(iverilog)),
        );
        let path = self.config.toolchain_config.trim().to_string();
        if path.is_empty() {
            self.toolchain = None;
            self.toolchain_menu = None;
            return;
        }
        let tools = digital_hdl::HdlTools::detect();
        match digital_hdl::load_toolchain(Path::new(&path), &tools) {
            Ok((cfg, menu)) => {
                self.toolchain = Some(cfg);
                self.toolchain_menu = Some(menu);
            }
            Err(_) => {
                self.toolchain = None;
                self.toolchain_menu = None;
                let msg = format_placeholders(
                    t(self.lang, "msg_errorReadingToolchainConfig_N"),
                    &[&path],
                );
                self.show_toast(msg, ToastTone::Err, cx);
            }
        }
    }

    fn pick_toolchain_config(&mut self, cx: &mut Context<Self>) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Toolchain", &["config", "xml"])
            .pick_file()
        else {
            return;
        };
        self.config.toolchain_config = path.to_string_lossy().into_owned();
        let _ = config::save(&self.config);
        self.reload_toolchain(cx);
        if self.toolchain.is_some() {
            self.show_toast(t(self.lang, "toast.toolchain_loaded"), ToastTone::Ok, cx);
        }
    }

    fn run_toolchain_command(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(config) = self.toolchain.clone() else {
            self.show_toast(t(self.lang, "toast.toolchain_none"), ToastTone::Info, cx);
            return;
        };
        let Some(dig_file) = self.doc.path.clone() else {
            self.show_toast(t(self.lang, "error.save_failed"), ToastTone::Warn, cx);
            return;
        };
        let model = digital_hdl::HDLModel::create(self.doc.circuit(), &self.sim_library, None).ok();
        match config.run_command_by_index(index, &dig_file, model.as_ref(), None) {
            Ok(out) => {
                let trimmed = out.trim();
                let msg = if trimmed.is_empty() {
                    t(self.lang, "toast.toolchain_done").to_owned()
                } else {
                    format!("{}: {trimmed}", t(self.lang, "toast.toolchain_done"))
                };
                self.show_toast(msg, ToastTone::Ok, cx);
            }
            Err(err) => {
                let title = t(self.lang, "cmd.toolchain").to_owned();
                self.open_error_dialog(title, err.0.clone(), Some(err.0), cx);
            }
        }
    }

    fn peripheral_config_path() -> PathBuf {
        config::config_dir().join("peripherals.json")
    }

    fn save_peripheral_config(&mut self, cx: &mut Context<Self>) {
        let Some(v) = &self.periph_view else {
            return;
        };
        let text = v.read(cx).to_config();
        let path = Self::peripheral_config_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, text);
    }

    fn open_new_window(&mut self, cx: &mut Context<Self>) {
        self.open_new_window_with_path(None, cx);
    }

    fn open_new_window_with_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        let extra = self.extra_lib_dirs.clone();
        let bounds = clamped_window_bounds(cx, 1440.0, 900.0);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Digital-RS".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(1080.), px(680.))),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| Shell::new(path, extra, false, window, cx)),
        )
        .detach_and_log_err(cx);
    }

    fn save_window_bounds(&mut self, window: &Window) {
        let b = window.bounds();
        self.config.window_bounds = Some(WindowBoundsConfig::new(
            b.origin.x.as_f32(),
            b.origin.y.as_f32(),
            b.size.width.as_f32(),
            b.size.height.as_f32(),
        ));
        let _ = config::save(&self.config);
    }

    fn on_window_should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.allow_close || !self.doc.dirty {
            self.save_window_bounds(window);
            return true;
        }
        self.pending_close = Some(PendingClose::Window);
        self.confirm_close = true;
        cx.notify();
        false
    }

    fn finish_pending_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_close = false;
        self.allow_close = true;
        self.save_window_bounds(window);
        match self.pending_close.take() {
            Some(PendingClose::Window) => window.remove_window(),
            Some(PendingClose::Quit) => cx.quit(),
            None => {}
        }
    }

    fn on_drop_files(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = paths
            .paths()
            .iter()
            .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dig")))
            .or_else(|| paths.paths().first())
            .cloned()
        else {
            return;
        };
        if path.is_file() {
            self.open_document_path(&path, window, cx);
        }
    }

    fn render_confirm_close(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tk = &theme.tokens;
        let lang = self.lang;
        let cancel_key = hover_key("confirm-cancel");
        let discard_key = hover_key("confirm-discard");
        let save_key = hover_key("confirm-save");
        let cancel = div()
            .id("confirm-cancel")
            .on_hover(self.hover_listener(cx, cancel_key))
            .on_click(cx.listener(|this: &mut Self, _: &ClickEvent, _window, cx| {
                this.confirm_close = false;
                this.pending_close = None;
                cx.notify();
            }))
            .child(t(lang, "dialog.cancel"));
        let discard = div()
            .id("confirm-discard")
            .on_hover(self.hover_listener(cx, discard_key))
            .on_click(cx.listener(|this: &mut Self, _: &ClickEvent, window, cx| {
                this.finish_pending_close(window, cx);
            }))
            .child(t(lang, "dialog.discard"));
        let save = div()
            .id("confirm-save")
            .on_hover(self.hover_listener(cx, save_key))
            .on_click(cx.listener(|this: &mut Self, _: &ClickEvent, window, cx| {
                this.save_document(false, window, cx);
                if !this.doc.dirty {
                    this.finish_pending_close(window, cx);
                } else {
                    this.confirm_close = false;
                    this.pending_close = None;
                    cx.notify();
                }
            }))
            .child(t(lang, "dialog.save"));
        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * 0.75))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.radii.md))
                    .p(px(theme.sizes.lg))
                    .child(
                        div()
                            .text_size(px(theme.sizes.lg))
                            .text_color(tk.ink)
                            .child(t(lang, "dialog.unsaved_title")),
                    )
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .text_color(tk.ink2)
                            .child(t(lang, "dialog.unsaved_body")),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(theme.radii.sm))
                            .child(styled_button(
                                cancel,
                                cancel_key,
                                &theme,
                                BtnKind::Secondary,
                                self.hovered == Some(cancel_key),
                            ))
                            .child(styled_button(
                                discard,
                                discard_key,
                                &theme,
                                BtnKind::Secondary,
                                self.hovered == Some(discard_key),
                            ))
                            .child(styled_button(
                                save,
                                save_key,
                                &theme,
                                BtnKind::Primary,
                                self.hovered == Some(save_key),
                            )),
                    ),
            )
    }

    fn flush_pending_intents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut from_palette = false;
        if let Some(cmd) = self.pending_palette_command.take() {
            from_palette = true;
            self.execute_command(cmd, window, cx);
        }
        if let Some(path) = self.pending_open_path.take() {
            self.open_document_path(&path, window, cx);
            if let Some((restore_path, row)) = self.pending_restore_row.take()
                && self.doc.path.as_deref() == Some(restore_path.as_path())
            {
                match restore_row_inputs_for_file(&restore_path, row) {
                    Ok(inputs) => self.apply_restore_inputs(&inputs, cx),
                    Err(err) => self.show_toast(err, ToastTone::Err, cx),
                }
            }
        }
        if from_palette && self.any_overlay_open() {
            self.focus_overlay = true;
        }
        self.apply_pending_focus(window, cx);
    }

    fn apply_pending_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_overlay {
            self.focus_overlay = false;
            self.refocus_canvas = false;
            if let Some(handle) = self.active_overlay_focus(cx) {
                window.focus(&handle, cx);
            } else {
                self.focus_canvas(window, cx);
            }
            return;
        }
        if self.refocus_canvas {
            self.refocus_canvas = false;
            self.focus_canvas(window, cx);
        }
    }

    /// Focus handle of the topmost overlay that can take keyboard focus.
    fn active_overlay_focus(&self, cx: &App) -> Option<FocusHandle> {
        if let Some(v) = &self.prompt_dialog {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.export_dialog {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.data_table_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.graph_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.stats_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.find_panel {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.tutorial_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.generic_dialog {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.shape_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.periph_view {
            return v.read(cx).focus_handle();
        }
        if let Some(v) = &self.test_runner_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.test_editor_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.expr_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.data_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.attr_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.plugin_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.help_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.analysis_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.truth_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.hdl_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(v) = &self.fsm_view {
            return Some(v.read(cx).focus_handle(cx));
        }
        if let Some(d) = &self.palette_dialog {
            return Some(d.read(cx).input_focus_handle(cx));
        }
        None
    }

    // -----------------------------------------------------------------------
    // Layout pieces
    // -----------------------------------------------------------------------

    fn hover_listener(
        &self,
        cx: &Context<Self>,
        key: u64,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |this: &mut Self, hovered: &bool, _window, cx| {
            let next = if *hovered {
                Some(key)
            } else if this.hovered == Some(key) {
                None
            } else {
                this.hovered
            };
            if next != this.hovered {
                this.hovered = next;
                cx.notify();
            }
        })
    }

    fn traffic_light(
        &self,
        id: &'static str,
        color: Rgba,
        glyph: &'static str,
        action: WinAction,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = hover_key(id);
        let hovered = self.hovered == Some(key);
        let dot = div()
            .rounded_full()
            .bg(color)
            .border_1()
            .border_color(skin::alpha(gpui::rgba(0x000000), 0.14))
            .flex()
            .items_center()
            .justify_center()
            .font_weight(FontWeight::BOLD)
            .text_color(skin::alpha(gpui::rgba(0x000000), 0.55))
            .child(if hovered { glyph } else { "" })
            .with_spring(
                ElementId::named_usize(id, 1),
                gpui::SpringAnimation::new(skin::SPRING_JELLY)
                    .to(hovered)
                    .from(hovered),
                move |el: Div, phase: gpui::AnimationPhase| {
                    let t = phase.0;
                    let size = (12.0 + 4.0 * t).max(8.0);
                    el.w(px(size)).h(px(size)).text_size(px(size * 0.66))
                },
            );
        div()
            .id(id)
            .w(px(20.))
            .h(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(
                    move |this: &mut Self, _: &MouseDownEvent, window, cx| match action {
                        WinAction::Minimize => window.minimize_window(),
                        WinAction::Zoom => window.zoom_window(),
                        WinAction::Close => {
                            if this.on_window_should_close(window, cx) {
                                window.remove_window();
                            }
                        }
                    },
                ),
            )
            .child(dot)
    }

    fn title_icon_button(
        &self,
        id: &'static str,
        icon_name: &'static str,
        cmd: CommandId,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let tk = &theme.tokens;
        let key = hover_key(id);
        let hovered = self.hovered == Some(key);
        let base_bg = skin::alpha(tk.ink, 0.0);
        let hover_bg = if skin::is_modern(&theme) {
            skin::mix(tk.glass, tk.glass_rim, 0.35)
        } else {
            skin::alpha(tk.ink, 0.06)
        };
        let el = div()
            .id(id)
            .w(px(26.))
            .h(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme.radii.xl))
            .bg(base_bg)
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .on_click(
                cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                    this.execute_command(cmd, window, cx);
                }),
            )
            .child(icon(
                icon_name,
                15.0,
                if hovered { tk.ink } else { tk.ink2 },
            ));
        skin::spring_hover(
            skin::press_feedback(el, &theme),
            key,
            hovered,
            base_bg,
            hover_bg,
            base_bg,
            hover_bg,
            tk.ink2,
            tk.ink,
        )
    }

    fn tool_button(
        &self,
        id: &'static str,
        icon_name: &'static str,
        label: &'static str,
        kind: BtnKind,
        cmd: CommandId,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let disabled = self.command_disabled(cmd);
        let key = hover_key(id);
        let hovered = !disabled && self.hovered == Some(key);
        let kind = if disabled { BtnKind::Ghost } else { kind };
        let s = button_style(&theme, kind);
        let el = div()
            .id(id)
            .w(px(theme.layout.toolbar - 8.0))
            .h(px(theme.layout.toolbar - 8.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme.radii.xl))
            .border_1()
            .border_color(s.border)
            .bg(s.bg)
            .text_color(s.fg)
            .when(disabled, |d| d.opacity(0.32))
            .when(!disabled, |d| d.cursor_pointer())
            .when(!disabled, |d| d.on_hover(self.hover_listener(cx, key)))
            .tooltip(move |_, cx| cx.new(|_| TooltipLabel { text: label }).into())
            .tooltip_show_delay(Duration::from_millis(350))
            .on_click(
                cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                    this.execute_command(cmd, window, cx);
                }),
            )
            .child(icon(icon_name, 16.0, s.fg));
        skin::spring_hover(
            skin::press_feedback(el, &theme),
            key,
            hovered,
            s.bg,
            s.hover_bg,
            s.border,
            s.hover_border,
            s.fg,
            s.hover_fg,
        )
    }

    /// Toolbar Run button: shows a pulsing dot and "运行中" while simulating.
    fn run_button(
        &self,
        running: bool,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let key = hover_key("tb-run");
        let hovered = self.hovered == Some(key);
        let kind = if running {
            BtnKind::Primary
        } else {
            BtnKind::Ghost
        };
        let s = button_style(&theme, kind);
        let label = if running {
            t(lang, "toolbar.running")
        } else {
            t(lang, "toolbar.run")
        };
        let icon_el = if running {
            div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .child(icon("play.fill", 16.0, s.fg))
                .child(
                    div()
                        .absolute()
                        .top(px(-3.))
                        .right(px(-5.))
                        .child(skin::pulse_dot("run-pulse", theme.tokens.ok, 5.0)),
                )
        } else {
            div().child(icon("play.fill", 16.0, s.fg))
        };
        let el = div()
            .id("tb-run")
            .w(px(theme.layout.toolbar - 8.0))
            .h(px(theme.layout.toolbar - 8.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme.radii.xl))
            .border_1()
            .border_color(s.border)
            .bg(s.bg)
            .text_color(s.fg)
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .tooltip(move |_, cx| cx.new(|_| TooltipLabel { text: label }).into())
            .tooltip_show_delay(Duration::from_millis(350))
            .on_click(cx.listener(|this: &mut Self, _: &ClickEvent, window, cx| {
                this.execute_command(CommandId::Run, window, cx);
            }))
            .child(icon_el);
        skin::spring_hover(
            skin::press_feedback(el, &theme),
            key,
            hovered,
            s.bg,
            s.hover_bg,
            s.border,
            s.hover_border,
            s.fg,
            s.hover_fg,
        )
    }

    fn icon_button(
        &self,
        id: &'static str,
        icon_name: &'static str,
        label: &'static str,
        cmd: CommandId,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let tk = &theme.tokens;
        let key = hover_key(id);
        let hovered = self.hovered == Some(key);
        let base_bg = skin::alpha(tk.ink, 0.0);
        let hover_bg = if skin::is_modern(&theme) {
            skin::mix(tk.glass, tk.glass_rim, 0.35)
        } else {
            skin::alpha(tk.ink, 0.06)
        };
        let el = div()
            .id(id)
            .w(px(theme.layout.control))
            .h(px(theme.layout.control))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(theme.radii.xl))
            .bg(base_bg)
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .tooltip(move |_, cx| cx.new(|_| TooltipLabel { text: label }).into())
            .tooltip_show_delay(Duration::from_millis(350))
            .on_click(
                cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                    this.execute_command(cmd, window, cx);
                }),
            )
            .child(icon(
                icon_name,
                16.0,
                if hovered { tk.ink } else { tk.ink2 },
            ));
        skin::spring_hover(
            skin::press_feedback(el, &theme),
            key,
            hovered,
            base_bg,
            hover_bg,
            base_bg,
            hover_bg,
            tk.ink2,
            tk.ink,
        )
    }

    fn view_button(
        &self,
        id: &'static str,
        icon_name: &'static str,
        label: &'static str,
        mode: ViewMode,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let tk = &theme.tokens;
        let key = hover_key(id);
        let hovered = self.hovered == Some(key);
        let active = self.view_mode == mode;
        let glass = skin::is_modern(&theme);
        let base_bg = if active {
            tk.selection
        } else {
            skin::alpha(tk.raised, 0.0)
        };
        let base_fg = if active { tk.selection_ink } else { tk.ink2 };
        let base_border = if active {
            tk.selection_border
        } else {
            skin::alpha(tk.line, 0.0)
        };
        let hover_bg = if active {
            skin::mix(tk.selection, tk.glass_rim, 0.35)
        } else if glass {
            skin::hover_fill(&theme)
        } else {
            skin::alpha(tk.ink, 0.06)
        };
        let hover_fg = if active { tk.selection_ink } else { tk.ink };
        let hover_border = base_border;
        let el = div()
            .id(id)
            .h(px(theme.layout.control - 4.0))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(5.))
            .rounded(px(theme.radii.xl))
            .border_1()
            .bg(base_bg)
            .border_color(base_border)
            .text_size(px(theme.sizes.xs))
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(base_fg)
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .on_click(
                cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                    let cmd = match mode {
                        ViewMode::Schematic => CommandId::ViewSchematic,
                        ViewMode::Waveform => CommandId::ViewWaveform,
                        ViewMode::Tests => CommandId::ViewTests,
                    };
                    this.execute_command(cmd, window, cx);
                }),
            )
            .child(icon(icon_name, 13.0, base_fg))
            .child(label);
        let el = if active {
            el.shadow(skin::selection_shadows(&theme))
        } else {
            el
        };
        skin::spring_hover(
            skin::press_feedback(el, &theme),
            key,
            hovered,
            base_bg,
            hover_bg,
            base_border,
            hover_border,
            base_fg,
            hover_fg,
        )
    }

    fn render_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let tk = &theme.tokens;
        let _ = window;

        let lights = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(6.))
            .pr(px(2.))
            .child(self.traffic_light(
                "win-min",
                skin::traffic_yellow(),
                "\u{2212}",
                WinAction::Minimize,
                cx,
            ))
            .child(self.traffic_light("win-zoom", skin::traffic_green(), "+", WinAction::Zoom, cx))
            .child(self.traffic_light(
                "win-close",
                skin::traffic_red(),
                "\u{00d7}",
                WinAction::Close,
                cx,
            ));

        let mut menus = div().flex().items_center().gap(px(1.)).flex_shrink_0();
        let menu_bounds = self.menu_bounds.clone();
        for (idx, m) in MENUS.iter().enumerate() {
            let label = t(lang, m.label_key);
            let direct = m.entries.is_empty();
            let active = !direct && self.open_menu == Some(idx);
            let key = hover_key(&format!("menu-top-{idx}"));
            let hovered = self.hovered == Some(key);
            let base_bg = if active {
                tk.selection
            } else {
                skin::alpha(tk.raised, 0.0)
            };
            let base_fg = if active { tk.selection_ink } else { tk.ink2 };
            let base_border = if active {
                tk.selection_border
            } else {
                skin::alpha(tk.line, 0.0)
            };
            let item = div()
                .id(("menu-top", idx))
                .px(px(8.))
                .h(px(26.))
                .flex()
                .items_center()
                .rounded(px(theme.radii.sm))
                .bg(base_bg)
                .text_size(px(theme.sizes.sm))
                .text_color(base_fg)
                .cursor_pointer()
                .on_hover(self.hover_listener(cx, key))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this: &mut Self, _, _, cx| {
                        if direct {
                            this.open_menu = None;
                            this.open_settings(cx);
                        } else {
                            this.open_menu = if this.open_menu == Some(idx) {
                                None
                            } else {
                                Some(idx)
                            };
                            this.menu_seq = this.menu_seq.wrapping_add(1);
                        }
                        cx.notify();
                    }),
                )
                .child(label);
            menus = menus.child(skin::spring_hover(
                skin::press_feedback(item, &theme),
                key,
                hovered,
                base_bg,
                if active {
                    skin::mix(tk.selection, tk.glass_rim, 0.35)
                } else {
                    skin::hover_fill(&theme)
                },
                base_border,
                base_border,
                base_fg,
                tk.ink,
            ));
        }
        if let Some(tc) = &self.toolchain_menu {
            let active = self.toolchain_open;
            let key = hover_key("menu-toolchain");
            let hovered = self.hovered == Some(key);
            let base_bg = if active {
                tk.selection
            } else {
                skin::alpha(tk.raised, 0.0)
            };
            let base_fg = if active { tk.selection_ink } else { tk.ink2 };
            let base_border = if active {
                tk.selection_border
            } else {
                skin::alpha(tk.line, 0.0)
            };
            let item = div()
                .id("menu-toolchain")
                .px(px(8.))
                .h(px(26.))
                .flex()
                .items_center()
                .rounded(px(theme.radii.sm))
                .bg(base_bg)
                .text_size(px(theme.sizes.sm))
                .text_color(base_fg)
                .cursor_pointer()
                .on_hover(self.hover_listener(cx, key))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.toolchain_open = !this.toolchain_open;
                        this.open_menu = None;
                        this.menu_seq = this.menu_seq.wrapping_add(1);
                        cx.notify();
                    }),
                )
                .child(tc.title.clone());
            menus = menus.child(skin::spring_hover(
                skin::press_feedback(item, &theme),
                key,
                hovered,
                base_bg,
                if active {
                    skin::mix(tk.selection, tk.glass_rim, 0.35)
                } else {
                    skin::hover_fill(&theme)
                },
                base_border,
                base_border,
                base_fg,
                tk.ink,
            ));
        }
        menus = menus.on_children_prepainted(move |bounds, _window, _cx| {
            *menu_bounds.borrow_mut() = bounds;
        });

        let mut bar = div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(theme.layout.titlebar))
            .px(px(theme.sizes.sm))
            .gap(px(theme.radii.sm));
        if skin::is_modern(&theme) {
            bar = bar
                .mx(px(theme.radii.sm))
                .mt(px(theme.radii.sm))
                .w_full()
                .rounded(px(theme.radii.lg))
                .bg(skin::glass_fill(&theme, false))
                .border_1()
                .border_color(skin::alpha(tk.glass_border, 0.9))
                .shadow(skin::glass_shadows(&theme));
        }
        bar.child(
            div()
                .flex()
                .items_center()
                .gap(px(theme.radii.sm))
                .flex_shrink_0()
                .child(menus),
        )
        .child(
            div()
                .id("titlebar-drag")
                .window_control_area(WindowControlArea::Drag)
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(theme.sizes.sm))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tk.ink)
                        .child(doc_title(&self.doc, lang)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .flex_shrink_0()
                .child(self.title_icon_button(
                    "title-palette",
                    "command",
                    CommandId::CommandPalette,
                    cx,
                ))
                .child(lights),
        )
    }
    fn render_menu_dropdown(&self, idx: usize, cx: &mut Context<Self>) -> Option<Div> {
        let menu = MENUS.get(idx)?;
        if menu.entries.is_empty() {
            return None;
        }
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let tk = &theme.tokens;
        let left_px = self
            .menu_bounds
            .borrow()
            .get(idx)
            .map(|b| b.origin.x.as_f32())
            .unwrap_or(122.0 + idx as f32 * 52.0);
        let mut col = skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .gap(px(1.))
            .w(px(theme.layout.menu_width))
            .p(px(5.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (row_i, entry) in menu.entries.iter().enumerate() {
            match entry {
                MenuEntry::Item(id) => {
                    let label = id.label(lang);
                    let hint = id.shortcut_label();
                    let key = hover_key(&format!("menu-{idx}-{row_i}"));
                    let hovered = self.hovered == Some(key);
                    let base_bg = skin::alpha(tk.raised, 0.0);
                    let el = div()
                        .id(("menu-item", row_i))
                        .flex()
                        .items_center()
                        .justify_between()
                        .h(px(24.))
                        .px(px(8.))
                        .rounded(px(5.))
                        .bg(base_bg)
                        .text_size(px(theme.sizes.sm))
                        .text_color(tk.ink)
                        .cursor_pointer()
                        .on_hover(self.hover_listener(cx, key))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this: &mut Self, _, window, cx| {
                                cx.stop_propagation();
                                this.open_menu = None;
                                this.execute_command(*id, window, cx);
                            }),
                        )
                        .child(label)
                        .child(
                            div()
                                .text_size(px(theme.sizes.xs))
                                .text_color(if hovered { tk.ink2 } else { tk.ink3 })
                                .child(hint),
                        );
                    col = col.child(skin::spring_hover(
                        skin::press_feedback(el, &theme),
                        key,
                        hovered,
                        base_bg,
                        tk.selection,
                        base_bg,
                        tk.selection_border,
                        tk.ink,
                        tk.selection_ink,
                    ));
                }
                MenuEntry::Separator => {
                    col = col.child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(tk.line));
                }
            }
        }
        if idx == 0 {
            let recent: Vec<String> = self
                .config
                .existing_recent()
                .into_iter()
                .take(self.config.effective_recent_limit())
                .map(str::to_string)
                .collect();
            if !recent.is_empty() {
                col = col.child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(tk.line));
                col = col.child(
                    div()
                        .px(px(8.))
                        .pb(px(2.))
                        .text_size(px(theme.sizes.xs))
                        .text_color(tk.ink3)
                        .child(t(lang, "panel.recent")),
                );
                for (ri, path) in recent.into_iter().enumerate() {
                    let label = Path::new(&path)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.clone());
                    let key = hover_key(&format!("menu-recent-{ri}"));
                    let hovered = self.hovered == Some(key);
                    let base_bg = skin::alpha(tk.raised, 0.0);
                    let open_path = path.clone();
                    let new_path = path.clone();
                    let new_key = hover_key(&format!("menu-recent-new-{ri}"));
                    let el = div()
                        .id(("menu-recent", ri))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .h(px(24.))
                        .px(px(8.))
                        .rounded(px(5.))
                        .bg(base_bg)
                        .text_size(px(theme.sizes.sm))
                        .text_color(tk.ink)
                        .cursor_pointer()
                        .on_hover(self.hover_listener(cx, key))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this: &mut Self, _, window, cx| {
                                cx.stop_propagation();
                                this.open_menu = None;
                                this.open_document_path(Path::new(&open_path), window, cx);
                            }),
                        )
                        .child(div().truncate().child(label))
                        .child(
                            div()
                                .id(("menu-recent-new", ri))
                                .flex_shrink_0()
                                .px(px(4.))
                                .rounded(px(4.))
                                .text_size(px(theme.sizes.xs))
                                .text_color(tk.ink3)
                                .cursor_pointer()
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this: &mut Self, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_menu = None;
                                        this.open_new_window_with_path(
                                            Some(PathBuf::from(&new_path)),
                                            cx,
                                        );
                                    }),
                                )
                                .child("\u{2197}"),
                        );
                    let _ = new_key;
                    col = col.child(skin::spring_hover(
                        skin::press_feedback(el, &theme),
                        key,
                        hovered,
                        base_bg,
                        tk.selection,
                        base_bg,
                        tk.selection_border,
                        tk.ink,
                        tk.selection_ink,
                    ));
                }
            }
        }
        Some(
            div()
                .absolute()
                .top(px(theme.layout.titlebar + 2.0))
                .left(px(left_px))
                .child(skin::fade_slide_in(
                    col,
                    hover_key(&format!("menu-anim-{}-{idx}", self.menu_seq)),
                    140,
                    6.0,
                )),
        )
    }

    fn render_toolchain_dropdown(&self, cx: &Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let tk = &theme.tokens;
        let Some(menu) = &self.toolchain_menu else {
            return div();
        };
        let mut col = skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .gap(px(1.))
            .w(px(theme.layout.menu_width + 40.0))
            .p(px(5.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (i, item) in menu.items.iter().enumerate() {
            let key = hover_key(&format!("toolchain-item-{i}"));
            let hovered = self.hovered == Some(key);
            let base_bg = skin::alpha(tk.raised, 0.0);
            let command_index = item.command_index;
            let enabled = item.enabled;
            let el = div()
                .id(("toolchain-item", i))
                .flex()
                .items_center()
                .justify_between()
                .h(px(24.))
                .px(px(8.))
                .rounded(px(5.))
                .bg(base_bg)
                .text_size(px(theme.sizes.sm))
                .text_color(if enabled { tk.ink } else { tk.ink3 })
                .cursor_pointer()
                .on_hover(self.hover_listener(cx, key))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this: &mut Self, _, _, cx| {
                        cx.stop_propagation();
                        this.toolchain_open = false;
                        if enabled {
                            this.run_toolchain_command(command_index, cx);
                        }
                    }),
                )
                .child(item.name.clone())
                .child(
                    div()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tk.ink3)
                        .child(item.requires_hdl.clone().unwrap_or_default()),
                );
            col = col.child(skin::spring_hover(
                skin::press_feedback(el, &theme),
                key,
                hovered,
                base_bg,
                tk.selection,
                base_bg,
                tk.selection_border,
                tk.ink,
                tk.selection_ink,
            ));
        }
        if !menu.tools.is_empty() {
            col = col.child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(tk.line));
            col = col.child(
                div()
                    .px(px(8.))
                    .pb(px(2.))
                    .text_size(px(theme.sizes.xs))
                    .text_color(tk.ink3)
                    .child(t(lang, "toolchain.tools")),
            );
            for tool in &menu.tools {
                let status = if tool.available {
                    t(lang, "toolchain.available").to_owned()
                } else {
                    tool.hint
                        .clone()
                        .unwrap_or_else(|| t(lang, "toolchain.missing").to_owned())
                };
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .h(px(22.))
                        .px(px(8.))
                        .text_size(px(theme.sizes.xs))
                        .text_color(if tool.available { tk.ok } else { tk.ink3 })
                        .child(tool.name)
                        .child(div().truncate().child(status)),
                );
            }
        }
        let left_px = self
            .menu_bounds
            .borrow()
            .last()
            .map(|b| b.origin.x.as_f32() + b.size.width.as_f32())
            .unwrap_or(360.0);
        div()
            .absolute()
            .top(px(theme.layout.titlebar + 2.0))
            .left(px(left_px))
            .child(skin::fade_slide_in(
                col,
                hover_key(&format!("toolchain-anim-{}", self.menu_seq)),
                140,
                6.0,
            ))
    }

    fn render_tabbar(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let tk = &theme.tokens;
        let key = hover_key("tab-close");
        let hovered = self.hovered == Some(key);
        let close = div()
            .id("tab-close")
            .w(px(16.))
            .h(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.execute_command(CommandId::Close, window, cx);
                }),
            )
            .child(icon("xmark", 10.0, if hovered { tk.ink } else { tk.ink3 }));
        let close = skin::spring_hover(
            skin::press_feedback(close, &theme),
            key,
            hovered,
            skin::alpha(tk.ink, 0.0),
            skin::hover_fill(&theme),
            skin::alpha(tk.line, 0.0),
            skin::alpha(tk.line, 0.0),
            tk.ink3,
            tk.ink,
        );

        let glass = skin::is_modern(&theme);
        div()
            .flex()
            .items_center()
            .w_full()
            .h(px(theme.layout.tabbar))
            .px(px(theme.radii.md))
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(theme.layout.tabbar - 6.0))
                    .px(px(12.))
                    .rounded(px(theme.radii.xl))
                    .bg(if glass { tk.glass } else { tk.surface })
                    .border_1()
                    .border_color(if glass { tk.glass_border } else { tk.line })
                    .shadow(if glass {
                        skin::glass_shadows(&theme)
                    } else {
                        skin::shadow_sm(&theme)
                    })
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tk.ink)
                    .child(if self.doc.dirty {
                        div().w(px(6.)).h(px(6.)).rounded_full().bg(tk.accent)
                    } else {
                        div()
                    })
                    .child(doc_title(&self.doc, lang))
                    .child(close),
            )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let tk = &theme.tokens;

        let sim_running = self
            .sim
            .as_ref()
            .map(|s| s.is_running() || s.is_real_time_running())
            .unwrap_or(false);
        let zoom_pct = format!("{}%", (self.canvas.read(cx).zoom() * 100.0).round() as i32);
        let tool_kind = |on: bool| {
            if on {
                BtnKind::ToolActive
            } else {
                BtnKind::Tool
            }
        };
        let sep = || div().w(px(1.)).h(px(18.)).bg(tk.line).mx(px(4.));

        let left = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(self.tool_button(
                "tb-new",
                "doc.badge.plus",
                t(lang, "toolbar.new"),
                BtnKind::Ghost,
                CommandId::New,
                cx,
            ))
            .child(self.tool_button(
                "tb-open",
                "folder",
                t(lang, "toolbar.open"),
                BtnKind::Ghost,
                CommandId::Open,
                cx,
            ))
            .child(self.tool_button(
                "tb-save",
                "square.and.arrow.down",
                t(lang, "toolbar.save"),
                BtnKind::Ghost,
                CommandId::Save,
                cx,
            ))
            .child(sep())
            .child(self.tool_button(
                "tb-undo",
                "arrow.uturn.backward",
                t(lang, "toolbar.undo"),
                BtnKind::Ghost,
                CommandId::Undo,
                cx,
            ))
            .child(self.tool_button(
                "tb-redo",
                "arrow.uturn.forward",
                t(lang, "toolbar.redo"),
                BtnKind::Ghost,
                CommandId::Redo,
                cx,
            ))
            .child(sep())
            .child(self.tool_button(
                "tb-select",
                "cursorarrow",
                t(lang, "toolbar.select"),
                tool_kind(matches!(self.tool, CanvasTool::Select)),
                CommandId::ToolSelect,
                cx,
            ))
            .child(self.tool_button(
                "tb-wire",
                "line.diagonal",
                t(lang, "toolbar.wire"),
                tool_kind(matches!(self.tool, CanvasTool::Wire)),
                CommandId::ToolWire,
                cx,
            ))
            .child(self.tool_button(
                "tb-rotate",
                "rotate.right",
                t(lang, "canvas.rotate"),
                BtnKind::Ghost,
                CommandId::Rotate,
                cx,
            ));

        let view_seg = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .p(px(2.))
            .rounded(px(theme.radii.xl))
            .border_1()
            .border_color(if skin::is_modern(&theme) {
                tk.glass_border
            } else {
                skin::alpha(tk.line, 0.0)
            })
            .bg(if skin::is_modern(&theme) {
                skin::alpha(tk.glass, 0.55)
            } else {
                skin::alpha(tk.ink, 0.06)
            })
            .child(self.view_button(
                "view-schematic",
                "square.on.square",
                t(lang, "toolbar.schematic"),
                ViewMode::Schematic,
                cx,
            ))
            .child(self.view_button(
                "view-waveform",
                "waveform",
                t(lang, "toolbar.waveform"),
                ViewMode::Waveform,
                cx,
            ))
            .child(self.view_button(
                "view-tests",
                "list.bullet.rectangle",
                t(lang, "toolbar.tests"),
                ViewMode::Tests,
                cx,
            ));

        let right = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(self.run_button(sim_running, cx))
            .child(self.tool_button(
                "tb-stop",
                "stop.fill",
                t(lang, "toolbar.stop"),
                BtnKind::Ghost,
                CommandId::Stop,
                cx,
            ))
            .child(self.tool_button(
                "tb-step",
                "forward.end.fill",
                t(lang, "toolbar.step"),
                BtnKind::Ghost,
                CommandId::Step,
                cx,
            ))
            .child(self.tool_button(
                "tb-reset",
                "arrow.counterclockwise",
                t(lang, "toolbar.reset"),
                BtnKind::Ghost,
                CommandId::ResetSim,
                cx,
            ))
            .child(sep())
            .child(self.icon_button(
                "tb-zoom-out",
                "minus.magnifyingglass",
                t(lang, "toolbar.zoom_out"),
                CommandId::ZoomOut,
                cx,
            ))
            .child(
                div()
                    .min_w(px(44.))
                    .text_center()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tk.ink2)
                    .child(zoom_pct),
            )
            .child(self.icon_button(
                "tb-zoom-in",
                "plus.magnifyingglass",
                t(lang, "toolbar.zoom_in"),
                CommandId::ZoomIn,
                cx,
            ))
            .child(self.tool_button(
                "tb-fit",
                "arrow.up.left.and.arrow.down.right",
                t(lang, "toolbar.fit"),
                BtnKind::Ghost,
                CommandId::Fit,
                cx,
            ))
            .child(sep())
            .child(self.tool_button(
                "tb-tests",
                "checkmark.circle",
                t(lang, "toolbar.tests_run"),
                BtnKind::Ghost,
                CommandId::RunTests,
                cx,
            ))
            .child(self.tool_button(
                "tb-table",
                "tablecells",
                t(lang, "toolbar.data_table"),
                BtnKind::Ghost,
                CommandId::DataTable,
                cx,
            ))
            .child(self.tool_button(
                "tb-truth",
                "grid",
                t(lang, "toolbar.truth_table"),
                BtnKind::Ghost,
                CommandId::TruthTable,
                cx,
            ))
            .child(self.tool_button(
                "tb-graph",
                "waveform",
                t(lang, "toolbar.data_graph"),
                BtnKind::Ghost,
                CommandId::DataGraph,
                cx,
            ))
            .child(sep())
            .child(self.tool_button(
                "tb-demo",
                "rectangle.portrait.and.arrow.right",
                t(lang, "toolbar.demo"),
                if self.demo_mode {
                    BtnKind::ToolActive
                } else {
                    BtnKind::Ghost
                },
                CommandId::DemoMode,
                cx,
            ))
            .child(self.tool_button(
                "tb-tree",
                "sidebar.left",
                t(lang, "toolbar.tree"),
                if self.left_visible {
                    BtnKind::ToolActive
                } else {
                    BtnKind::Ghost
                },
                CommandId::ToggleLeftPanel,
                cx,
            ));

        let mut bar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.radii.sm))
            .w_full()
            .h(px(theme.layout.toolbar))
            .px(px(theme.sizes.sm));
        if skin::is_modern(&theme) {
            bar = bar
                .mx(px(theme.radii.sm))
                .mb(px(theme.radii.xs))
                .w_full()
                .rounded(px(theme.radii.lg))
                .bg(skin::glass_fill(&theme, false))
                .border_1()
                .border_color(skin::alpha(tk.glass_border, 0.9))
                .shadow(skin::glass_shadows(&theme));
        } else {
            bar = bar.border_b_1().border_color(tk.line);
        }
        bar.child(left).child(view_seg).child(right)
    }

    fn render_library_section(
        &self,
        label: String,
        count: usize,
        collapsed: bool,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let tk = &theme.tokens;
        let key = hover_key(&format!("lib-sec-{index}"));
        let hovered = self.hovered == Some(key);
        let base_bg = skin::alpha(tk.ink, 0.0);
        let el = div()
            .id(("lib-sec", index))
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(26.))
            .px(px(6.))
            .mt(px(4.))
            .rounded(px(theme.radii.sm))
            .bg(base_bg)
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this: &mut Self, _, _, cx| {
                    let opening = this.collapsed_cats[index];
                    this.collapsed_cats[index] = !opening;
                    this.lib_toggle = Some(LibToggle {
                        index,
                        started: Instant::now(),
                        opening,
                    });
                    cx.notify();
                }),
            )
            .child(icon(
                if collapsed {
                    "chevron.right"
                } else {
                    "chevron.down"
                },
                10.0,
                tk.ink3,
            ))
            .child(
                div()
                    .flex_1()
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tk.ink3)
                    .child(label),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tk.ink3)
                    .child(count.to_string()),
            );
        skin::spring_hover(
            skin::press_feedback(el, &theme),
            key,
            hovered,
            base_bg,
            skin::hover_fill(&theme),
            skin::alpha(tk.line, 0.0),
            skin::alpha(tk.line, 0.0),
            tk.ink3,
            tk.ink2,
        )
    }

    fn render_left_panel(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let query = self.library_query.trim();
        let searching = !query.is_empty();
        let builtin_hits = search_builtins(query);
        let circuit_hits = search_circuits(query, &self.library_circuits);
        let total = builtin_hits.len() + circuit_hits.len();

        let mut list = div()
            .id("library-list")
            .flex()
            .flex_col()
            .gap(px(1.))
            .p(px(6.))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll();

        let anim_for = |index: usize| -> Option<(f32, bool)> {
            if searching {
                return None;
            }
            let a = self.lib_toggle.as_ref().filter(|a| a.index == index)?;
            let p = (a.started.elapsed().as_secs_f32() * 1000.0 / LIB_TOGGLE_MS).clamp(0.0, 1.0);
            if p >= 1.0 { None } else { Some((p, a.opening)) }
        };
        let row_pitch = theme.layout.row + 1.0;
        for cat in Category::ALL {
            let hits: Vec<&'static digital_rs::library::Builtin> = builtin_hits
                .iter()
                .filter(|(_, b)| b.category == cat)
                .map(|(_, b)| *b)
                .collect();
            if hits.is_empty() {
                continue;
            }
            let index = cat as usize;
            let collapsed = !searching && self.collapsed_cats[index];
            list = list.child(self.render_library_section(
                cat.label(lang).to_string(),
                hits.len(),
                collapsed,
                index,
                cx,
            ));
            let anim = anim_for(index);
            if collapsed && anim.is_none() {
                continue;
            }
            let row_count = hits.len();
            let mut body = div().flex().flex_col().gap(px(1.));
            for b in hits {
                let name = b.element_name;
                let selected = matches!(&self.tool, CanvasTool::Place(p) if p == name);
                let hkey = hover_key(&format!("lib-{name}"));
                body = body.child(library_row(
                    localized_element_name(lang, name, b.label),
                    short_element_name(name),
                    element_icon(name),
                    &theme,
                    selected,
                    name.to_string(),
                    self.hovered == Some(hkey),
                    cx,
                ));
            }
            list = list.child(accordion_body(body, anim, row_count, row_pitch));
        }

        if !circuit_hits.is_empty() {
            let collapsed = !searching && self.collapsed_cats[9];
            list = list.child(self.render_library_section(
                t(lang, "panel.library_circuits").to_string(),
                circuit_hits.len(),
                collapsed,
                9,
                cx,
            ));
            let anim = anim_for(9);
            if !(collapsed && anim.is_none()) {
                let shown = circuit_hits.len().min(24);
                let mut body = div().flex().flex_col().gap(px(1.));
                for (_, idx) in circuit_hits.iter().take(24) {
                    let Some(c) = self.library_circuits.get(*idx) else {
                        continue;
                    };
                    let name = c.element_name.clone();
                    let selected = matches!(&self.tool, CanvasTool::Place(p) if *p == name);
                    let hkey = hover_key(&format!("lib-{name}"));
                    body = body.child(library_row(
                        c.display_name.clone(),
                        String::new(),
                        "doc.text",
                        &theme,
                        selected,
                        name,
                        self.hovered == Some(hkey),
                        cx,
                    ));
                }
                list = list.child(accordion_body(body, anim, shown, row_pitch));
            }
        }

        let panel = skin::glass_panel(&theme)
            .flex()
            .flex_col()
            .h_full()
            .w(px(theme.layout.left_panel))
            .flex_shrink_0()
            .overflow_hidden()
            .child(section_header(
                t(lang, "panel.library").to_string(),
                total.to_string(),
                &theme,
            ))
            .child(
                div()
                    .px(px(6.0))
                    .pb(px(6.0))
                    .child(self.search_input.clone()),
            )
            .child(list);
        let target = if self.left_visible {
            theme.layout.left_panel
        } else {
            0.0
        };
        div().child(skin::spring_width(
            panel,
            hover_key("left-panel-spring"),
            target,
            target,
        ))
    }
    fn render_center(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let tk = &theme.tokens;
        let mut wrap = skin::canvas_frame(&theme)
            .relative()
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .overflow_hidden()
            .flex()
            .flex_col();

        match self.view_mode {
            ViewMode::Schematic => {
                wrap = wrap
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h(px(0.))
                            .child(self.canvas.clone()),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(theme.radii.md))
                            .left(px(theme.radii.md))
                            .px(px(theme.sizes.sm))
                            .h(px(theme.radii.xl))
                            .flex()
                            .items_center()
                            .rounded(px(theme.radii.xl))
                            .bg(skin::glass_fill(&theme, true))
                            .border_1()
                            .border_color(tk.glass_border)
                            .shadow(skin::glass_shadows(&theme))
                            .text_size(px(theme.sizes.xs))
                            .text_color(tk.ink2)
                            .child(format!(
                                "{} · {}",
                                t(lang, "canvas.sheet_label"),
                                doc_title(&self.doc, lang)
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .bottom(px(theme.radii.md))
                            .right(px(theme.radii.md))
                            .px(px(theme.sizes.sm))
                            .h(px(theme.radii.xl))
                            .flex()
                            .items_center()
                            .rounded(px(theme.radii.xl))
                            .bg(skin::glass_fill(&theme, true))
                            .border_1()
                            .border_color(tk.glass_border)
                            .shadow(skin::glass_shadows(&theme))
                            .text_size(px(theme.sizes.xs))
                            .text_color(tk.ink2)
                            .child(format!(
                                "{}%",
                                (self.canvas.read(cx).zoom() * 100.0).round() as i32
                            )),
                    );
                let sim_running = self
                    .sim
                    .as_ref()
                    .map(|s| s.is_running() || s.is_real_time_running())
                    .unwrap_or(false);
                if sim_running {
                    let steps = self.sim.as_ref().map(|s| s.steps()).unwrap_or(0);
                    let partial = self.sim_scope.as_ref().map(|s| s.elements.len());
                    let label = match partial {
                        Some(n) => format!(
                            "{} ({}) \u{00b7} {} {}",
                            t(lang, "status.running_partial"),
                            n,
                            t(lang, "status.steps"),
                            steps
                        ),
                        None => format!(
                            "{} \u{00b7} {} {}",
                            t(lang, "status.running"),
                            t(lang, "status.steps"),
                            steps
                        ),
                    };
                    wrap = wrap.child(
                        div()
                            .absolute()
                            .top(px(theme.radii.md))
                            .right(px(theme.radii.md))
                            .px(px(theme.sizes.sm))
                            .h(px(theme.radii.xl))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .rounded(px(theme.radii.xl))
                            .bg(skin::glass_fill(&theme, true))
                            .border_1()
                            .border_color(tk.glass_border)
                            .shadow(skin::glass_shadows(&theme))
                            .text_size(px(theme.sizes.xs))
                            .text_color(tk.ink2)
                            .child(skin::pulse_dot("canvas-run-pulse", tk.ok, 6.0))
                            .child(label),
                    );
                    wrap = wrap.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(2.))
                            .bg(skin::alpha(tk.ok, 0.55)),
                    );
                    if let Some(t0) = self.run_transition {
                        let prog = (t0.elapsed().as_secs_f32() * 1000.0 / 420.0).clamp(0.0, 1.0);
                        if prog < 1.0 {
                            let fade = 1.0 - prog;
                            let sweep = (prog * 1.3 - 0.3).clamp(0.0, 1.0);
                            wrap = wrap
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .size_full()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .absolute()
                                                .top_0()
                                                .left(relative(sweep))
                                                .w(relative(0.3))
                                                .h_full()
                                                .bg(skin::alpha(tk.ok, 0.12 * fade)),
                                        ),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .px(px(theme.sizes.lg))
                                                .h(px(theme.layout.toolbar - 8.0))
                                                .rounded(px(theme.radii.xl))
                                                .bg(skin::glass_fill(&theme, true))
                                                .border_1()
                                                .border_color(tk.glass_border)
                                                .shadow(skin::glass_shadows(&theme))
                                                .opacity(fade)
                                                .text_size(px(theme.sizes.sm))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(tk.ink)
                                                .child(skin::pulse_dot(
                                                    "run-start-pulse",
                                                    tk.ok,
                                                    8.0,
                                                ))
                                                .child(t(lang, "canvas.starting_sim")),
                                        ),
                                );
                        }
                    }
                }
            }
            ViewMode::Waveform => {
                wrap = wrap.child(
                    div()
                        .size_full()
                        .rounded(px(theme.radii.lg))
                        .overflow_hidden()
                        .child(self.wave_view.clone()),
                );
            }
            ViewMode::Tests => {
                let labels = test_labels(lang);
                let props = TestsProps {
                    id: "tests-view".to_owned(),
                    rows: self.test_rows.clone(),
                    selected: self.test_selected,
                    filter: self.test_filter,
                    labels,
                    summary: self.test_summary.clone(),
                    file_name: self.test_file.clone(),
                };
                let this = cx.entity();
                let this_row = this.clone();
                let this_run = this.clone();
                let this_rerun = this.clone();
                let handlers = TestsHandlers {
                    on_row: Some(Rc::new(move |ev, _w, cx| {
                        this_row.update(cx, |shell, cx| {
                            shell.test_selected = Some(ev.index);
                            cx.notify();
                        });
                    })),
                    on_run_all: Some(Rc::new(move |_ev, _w, cx| {
                        this_run.update(cx, |shell, cx| shell.run_tests(cx));
                    })),
                    on_rerun_failed: Some(Rc::new(move |_ev, _w, cx| {
                        this_rerun.update(cx, |shell, cx| shell.run_tests(cx));
                    })),
                };
                wrap = wrap.child(
                    div()
                        .size_full()
                        .rounded(px(theme.radii.lg))
                        .overflow_hidden()
                        .child(tests_view::render_with_handlers(&theme, &props, handlers)),
                );
            }
        }
        wrap
    }
    fn render_right_panel(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let tk = &theme.tokens;
        let mut body = div().flex().flex_col().gap(px(2.)).pb(px(theme.radii.sm));

        body = body.child(section_header(
            t(lang, "panel.inspector").to_string(),
            String::new(),
            &theme,
        ));

        if self.selected_elements.len() == 1 {
            let idx = self.selected_elements[0];
            if let Some(el) = self.doc.circuit().elements.get(idx) {
                body = body
                    .child(kv_row(
                        t(lang, "panel.field_type").to_string(),
                        el.element_name.clone(),
                        &theme,
                        true,
                    ))
                    .child(kv_row(
                        t(lang, "panel.field_position").to_string(),
                        format!("{}, {}", el.pos.0, el.pos.1),
                        &theme,
                        true,
                    ))
                    .child(kv_row(
                        t(lang, "panel.field_rotation").to_string(),
                        format!("{}", el.attributes.rotation()),
                        &theme,
                        false,
                    ));
                if el.element_name.ends_with(".dig") {
                    let open_key = hover_key("open-subcircuit");
                    let open_hovered = self.hovered == Some(open_key);
                    let open = div()
                        .id("open-subcircuit")
                        .on_hover(self.hover_listener(cx, open_key))
                        .on_click(cx.listener(|this: &mut Self, _: &ClickEvent, window, cx| {
                            if let Some(&idx) = this.selected_elements.first()
                                && let Some(path) = this.doc.subcircuit_source_path(idx)
                            {
                                this.open_document_path(&path, window, cx);
                            }
                        }))
                        .child(t(lang, "attr.open_circuit"));
                    body = body.child(div().px(px(theme.sizes.sm)).child(styled_button(
                        open,
                        open_key,
                        &theme,
                        BtnKind::Secondary,
                        open_hovered,
                    )));
                }
                let apply_key = hover_key("apply-label");
                let apply_hovered = self.hovered == Some(apply_key);
                let apply = div()
                    .id("apply-label")
                    .on_hover(self.hover_listener(cx, apply_key))
                    .on_click(cx.listener(|this: &mut Self, _: &ClickEvent, _window, cx| {
                        let text = this.label_input.read(cx).content().to_string();
                        this.apply_label_text(text, cx);
                    }))
                    .child(t(lang, "dialog.ok"));
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(theme.radii.xs))
                        .px(px(theme.sizes.sm))
                        .pt(px(theme.radii.xs))
                        .child(
                            div()
                                .text_size(px(theme.sizes.xs))
                                .text_color(tk.ink3)
                                .child(t(lang, "panel.field_label")),
                        )
                        .child(self.label_input.clone())
                        .child(div().flex().justify_end().child(styled_button(
                            apply,
                            apply_key,
                            &theme,
                            BtnKind::Primary,
                            apply_hovered,
                        ))),
                );

                if el.element_name == "In" {
                    let cur = self
                        .sim
                        .as_ref()
                        .and_then(|s| {
                            s.input_signals()
                                .into_iter()
                                .find(|(i, _, _, _)| self.sim_element_to_full(*i) == idx)
                                .map(|(_, _, v, _)| v)
                        })
                        .unwrap_or(0);
                    let key = hover_key("toggle-insp-in");
                    let hovered = self.hovered == Some(key);
                    let kind = if cur & 1 == 1 {
                        BtnKind::Selected
                    } else {
                        BtnKind::Secondary
                    };
                    let btn = div()
                        .id("toggle-insp-in")
                        .on_hover(self.hover_listener(cx, key))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_sim_input(idx, cx);
                        }))
                        .child(format!("{}: {}", t(lang, "panel.field_state"), cur & 1));
                    body = body.child(
                        div()
                            .px(px(theme.sizes.sm))
                            .py(px(theme.radii.xs))
                            .child(styled_button_ex(btn, key, &theme, kind, hovered, true)),
                    );
                }

                if let Some(sim) = &self.sim {
                    let pins = sim.element_pin_snapshot(idx);
                    body = body.child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tk.ink3)
                            .px(px(theme.sizes.sm))
                            .pt(px(theme.radii.sm))
                            .child(t(lang, "panel.field_pins")),
                    );
                    for p in pins.into_iter().take(24) {
                        body = body.child(kv_row(
                            p.name,
                            format!("{} ({}b)", p.value, p.bits),
                            &theme,
                            true,
                        ));
                    }
                }
            }
        } else {
            let sim_running = self
                .sim
                .as_ref()
                .map(|s| s.is_running() || s.is_real_time_running())
                .unwrap_or(false);
            let partial = self.sim_scope.as_ref().map(|s| s.elements.len());
            if sim_running {
                let steps = self.sim.as_ref().map(|s| s.steps()).unwrap_or(0);
                let status = match partial {
                    Some(n) => format!("{} ({})", t(lang, "status.running_partial"), n),
                    None => t(lang, "status.running").to_owned(),
                };
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(theme.sizes.sm))
                        .py(px(theme.radii.sm))
                        .child(skin::pulse_dot("insp-pulse", tk.ok, 7.0))
                        .child(
                            div()
                                .text_size(px(theme.sizes.sm))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tk.ink)
                                .child(status),
                        ),
                );
                body = body
                    .child(kv_row(
                        t(lang, "status.steps").to_string(),
                        steps.to_string(),
                        &theme,
                        true,
                    ))
                    .child(kv_row(
                        t(lang, "panel.sim_scope").to_string(),
                        match partial {
                            Some(n) => format!("{} ({})", t(lang, "status.scope_partial"), n),
                            None => t(lang, "status.scope_full").to_owned(),
                        },
                        &theme,
                        false,
                    ));
            } else {
                if self.selected_elements.len() > 1 {
                    body = body.child(kv_row(
                        t(lang, "inspector.multi_selection").to_string(),
                        self.selected_elements.len().to_string(),
                        &theme,
                        false,
                    ));
                } else {
                    body = body.child(
                        div()
                            .px(px(theme.sizes.sm))
                            .py(px(theme.radii.sm))
                            .text_size(px(theme.sizes.sm))
                            .text_color(tk.ink3)
                            .child(t(lang, "panel.inspector_empty")),
                    );
                }
                body = body
                    .child(kv_row(
                        t(lang, "status.elements").to_string(),
                        self.doc.circuit().elements.len().to_string(),
                        &theme,
                        false,
                    ))
                    .child(kv_row(
                        t(lang, "status.wires").to_string(),
                        self.doc.circuit().wires.len().to_string(),
                        &theme,
                        false,
                    ));
            }

            body = body.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tk.ink3)
                    .px(px(theme.sizes.sm))
                    .pt(px(theme.radii.sm))
                    .child(t(lang, "panel.sim_inputs")),
            );
            let inputs = self
                .sim
                .as_ref()
                .map(|s| s.input_signals())
                .unwrap_or_default();
            for (i, label, value, bits) in inputs.into_iter().take(12) {
                let full = self.sim_element_to_full(i);
                let key = hover_key(&format!("sim-in-{full}"));
                let hovered = self.hovered == Some(key);
                let kind = if value != 0 {
                    BtnKind::Selected
                } else {
                    BtnKind::Secondary
                };
                let btn = div()
                    .id(("sim-in-btn", full))
                    .on_hover(self.hover_listener(cx, key))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_sim_input(full, cx);
                    }))
                    .child(format!("{}b: {}", bits, value));
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(theme.sizes.sm))
                        .py(px(2.))
                        .child(
                            div()
                                .text_size(px(theme.sizes.sm))
                                .text_color(tk.ink)
                                .child(if label.is_empty() {
                                    format!("#{i}")
                                } else {
                                    label
                                }),
                        )
                        .child(styled_button(btn, key, &theme, kind, hovered)),
                );
            }
            if sim_running {
                let outputs: Vec<(String, String)> = self
                    .sim
                    .as_ref()
                    .map(|sim| {
                        self.doc
                            .circuit()
                            .elements
                            .iter()
                            .enumerate()
                            .filter(|(_, el)| {
                                matches!(el.element_name.as_str(), "Out" | "LED" | "Probe")
                            })
                            .filter_map(|(i, el)| {
                                let sim_idx = self.full_element_to_sim(i)?;
                                let pin = sim.element_pin_snapshot(sim_idx).into_iter().next()?;
                                let label = el.attributes.label();
                                let name = if label.trim().is_empty() {
                                    el.element_name.clone()
                                } else {
                                    label
                                };
                                Some((name, format!("{} ({}b)", pin.value, pin.bits)))
                            })
                            .take(12)
                            .collect()
                    })
                    .unwrap_or_default();
                if !outputs.is_empty() {
                    body = body.child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tk.ink3)
                            .px(px(theme.sizes.sm))
                            .pt(px(theme.radii.sm))
                            .child(t(lang, "panel.sim_outputs")),
                    );
                    for (name, value) in outputs {
                        body = body.child(kv_row(name, value, &theme, true));
                    }
                }
            }
        }

        let panel = skin::glass_panel(&theme)
            .flex()
            .flex_col()
            .h_full()
            .w(px(theme.layout.right_panel))
            .flex_shrink_0()
            .overflow_hidden()
            .child(body);
        let target = if self.right_visible {
            theme.layout.right_panel
        } else {
            0.0
        };
        div().child(skin::spring_width(
            panel,
            hover_key("right-panel-spring"),
            target,
            target,
        ))
    }
    fn render_statusbar(&self, cx: &Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let tk = &theme.tokens;
        let running = self
            .sim
            .as_ref()
            .map(|s| s.is_running() || s.is_real_time_running())
            .unwrap_or(false);
        let partial = self.sim_scope.as_ref().map(|s| s.elements.len());
        let locked = self.doc.is_locked();
        let status_text = if running {
            match partial {
                Some(n) => format!("{} ({})", t(lang, "status.running_partial"), n),
                None => t(lang, "status.running").to_owned(),
            }
        } else if locked {
            t(lang, "canvas.locked").to_owned()
        } else if self.doc.dirty {
            t(lang, "status.editing").to_owned()
        } else if self.sim.is_some() {
            t(lang, "status.stopped").to_owned()
        } else {
            t(lang, "status.ready").to_owned()
        };
        let wiring = self.canvas.read(cx).is_wiring();
        let hint = if running {
            None
        } else {
            match &self.tool {
                CanvasTool::Place(_) => Some(t(lang, "status.hint_place")),
                CanvasTool::Wire => Some(t(lang, "status.hint_wire")),
                CanvasTool::Select if wiring => Some(t(lang, "status.hint_wiring")),
                _ => None,
            }
        };
        let status_msg = self
            .status_note
            .as_deref()
            .map(|note| localize_status_note(lang, note))
            .unwrap_or_else(|| hint.unwrap_or(&status_text).to_string());
        let dot_color = if running {
            tk.ok
        } else if locked {
            tk.ink3
        } else if self.doc.dirty {
            tk.warn
        } else {
            tk.ink3
        };
        let sep = || div().text_color(tk.ink3).child("\u{00b7}");

        let mut bar = div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(theme.layout.status))
            .px(px(theme.sizes.sm + 2.0))
            .text_size(px(theme.sizes.xs))
            .text_color(tk.ink2);
        if skin::is_modern(&theme) {
            bar = bar
                .mx(px(theme.radii.sm))
                .mb(px(theme.radii.sm))
                .w_full()
                .rounded(px(theme.radii.xl))
                .bg(skin::glass_fill(&theme, false))
                .border_1()
                .border_color(skin::alpha(tk.glass_border, 0.9))
                .shadow(skin::glass_shadows(&theme));
        } else {
            bar = bar.border_t_1().border_color(tk.line);
        }
        let mut left = div().flex().items_center().gap(px(8.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .when(running, |d| {
                    d.child(skin::pulse_dot("status-pulse", dot_color, 6.0))
                })
                .when(!running, |d| {
                    d.child(div().w(px(6.)).h(px(6.)).rounded_full().bg(dot_color))
                })
                .child(status_msg),
        );
        if running {
            let steps = self.sim.as_ref().map(|s| s.steps()).unwrap_or(0);
            left = left
                .child(sep())
                .child(format!("{} {}", t(lang, "status.steps"), steps))
                .child(sep())
                .child(match partial {
                    Some(n) => format!("{} {}", t(lang, "status.scope_partial"), n),
                    None => t(lang, "status.scope_full").to_owned(),
                });
        } else {
            left = left
                .child(sep())
                .child(format!(
                    "{} {}",
                    t(lang, "status.elements"),
                    self.doc.circuit().elements.len()
                ))
                .child(sep())
                .child(format!(
                    "{} {}",
                    t(lang, "status.wires"),
                    self.doc.circuit().wires.len()
                ));
        }
        bar.child(left).child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(format!(
                    "{} {}",
                    t(lang, "status.theme"),
                    t(lang, theme_key_for(Theme::of(cx).id))
                ))
                .child(sep())
                .child(format!(
                    "{} {}",
                    t(lang, "status.language"),
                    self.lang.name()
                )),
        )
    }
}

fn theme_key_for(id: ThemeId) -> &'static str {
    match id {
        ThemeId::ClearLight => "theme.clear_light",
        ThemeId::ClearDark => "theme.clear_dark",
        ThemeId::FrostLight => "theme.frost_light",
        ThemeId::FrostDark => "theme.frost_dark",
        ThemeId::Inkline => "theme.inkline",
        ThemeId::Graphite => "theme.graphite",
        ThemeId::Blueprint => "theme.blueprint",
        ThemeId::Phosphor => "theme.phosphor",
    }
}

/// Clips and scales a library category body while its accordion animates.
fn accordion_body(body: Div, anim: Option<(f32, bool)>, rows: usize, row_pitch: f32) -> Div {
    let Some((p, opening)) = anim else {
        return body;
    };
    let e = digital_rs::theme_fade::ease_standard(p);
    let frac = if opening { e } else { 1.0 - e };
    body.h(px(rows as f32 * row_pitch * frac))
        .overflow_hidden()
        .opacity(frac.max(0.0))
}

#[allow(clippy::too_many_arguments)]
fn library_row(
    title: impl Into<SharedString>,
    short: impl Into<SharedString>,
    icon_name: &'static str,
    theme: &Theme,
    selected: bool,
    element_name: String,
    hovered: bool,
    cx: &mut Context<Shell>,
) -> gpui::SpringAnimationElement<Stateful<Div>> {
    let title: SharedString = title.into();
    let short: SharedString = short.into();
    let tk = &theme.tokens;
    let key = hover_key(&format!("lib-{element_name}"));
    let drag_label = title.to_string();
    let drag_name = element_name.clone();
    let dbl_name = element_name.clone();
    let base_bg = if selected {
        tk.selection
    } else {
        skin::alpha(tk.raised, 0.0)
    };
    let base_fg = if selected { tk.selection_ink } else { tk.ink };
    let base_border = if selected {
        tk.selection_border
    } else {
        skin::alpha(tk.line, 0.0)
    };
    let mut el = div()
        .id(SharedString::from(format!("lib-{element_name}")))
        .flex()
        .items_center()
        .h(px(theme.layout.row))
        .pl(px(24.))
        .pr(px(8.))
        .rounded(px(theme.radii.sm))
        .border_1()
        .border_color(base_border)
        .bg(base_bg)
        .cursor_pointer()
        .on_hover(cx.listener(move |this: &mut Shell, hovered: &bool, _, cx| {
            let next = if *hovered {
                Some(key)
            } else if this.hovered == Some(key) {
                None
            } else {
                this.hovered
            };
            if next != this.hovered {
                this.hovered = next;
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this: &mut Shell, ev: &MouseDownEvent, _, cx| {
                if ev.click_count >= 2 {
                    let (x, y) = this.canvas.read(cx).viewport_center_snapped();
                    this.place_element_at(&dbl_name, (x, y), cx);
                    this.set_tool(CanvasTool::Select, cx);
                } else {
                    this.start_place(element_name.clone(), cx);
                }
            }),
        )
        .on_drag(
            LibraryDragItem::new(drag_name, drag_label),
            |item, _offset, _window, cx| cx.new(|_| LibraryDragPreview::new(item.label.clone())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .flex_1()
                .min_w(px(0.))
                .child(icon(
                    icon_name,
                    16.0,
                    if selected { tk.selection_ink } else { tk.ink2 },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(theme.sizes.sm))
                        .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                        .text_color(base_fg)
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tk.ink3)
                        .child(short),
                ),
        );
    if selected {
        el = el.shadow(skin::selection_shadows(theme));
    }
    skin::spring_hover(
        skin::press_feedback(el, theme),
        key,
        hovered,
        base_bg,
        if selected {
            skin::mix(tk.selection, tk.glass_rim, 0.35)
        } else {
            skin::hover_fill(theme)
        },
        base_border,
        base_border,
        base_fg,
        if selected { tk.selection_ink } else { tk.ink },
    )
}
impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.system_dark = is_dark_window(window);
        if !self.close_hook_installed {
            self.close_hook_installed = true;
            let entity = cx.entity();
            window.on_window_should_close(cx, move |window, cx| {
                entity.update(cx, |shell, cx| shell.on_window_should_close(window, cx))
            });
        }
        self.flush_pending_intents(window, cx);
        let overlay_open = self.any_overlay_open();
        if overlay_open != self.audit_overlay_open {
            self.audit_overlay_open = overlay_open;
            audit::log(if overlay_open {
                "overlay_open"
            } else {
                "overlay_close"
            });
        }
        let menu_open = self.open_menu.is_some() || self.toolchain_open;
        if menu_open != self.audit_menu_open {
            self.audit_menu_open = menu_open;
            audit::log(if menu_open { "menu_open" } else { "menu_close" });
        }
        let input_blocked = canvas_input_blocked(overlay_open, menu_open, self.demo_mode);
        self.canvas
            .update(cx, |c, cx| c.set_input_blocked(input_blocked, cx));
        if self.palette_needs_focus {
            self.palette_needs_focus = false;
            if let Some(d) = self.palette_dialog.clone() {
                d.update(cx, |d, cx| d.reset(window, cx));
            }
        }

        // Theme cross-fade tick (260 ms `motion.slow_ms` tokens, eased).
        if self.theme_fade.is_active() {
            let now = Instant::now();
            if self.theme_fade.is_done(now) {
                self.theme_fade.finish();
                let target = self.theme_fade.target();
                Theme::set(cx, target);
                self.sync_canvas_palette(cx);
            } else {
                let tokens = self.theme_fade.tokens(now);
                Theme::set_display_tokens(cx, self.theme_fade.target(), tokens);
                self.sync_canvas_palette(cx);
            }
            window.request_animation_frame();
        }

        // Continuous simulation tick while running.
        let sim_running = self.sim_running();
        self.canvas
            .update(cx, |c, cx| c.set_running(sim_running, cx));
        if sim_running {
            let now = Instant::now();
            let phase = (now.duration_since(self.sim_clock).as_secs_f32() / 1.1).rem_euclid(1.0);
            self.canvas
                .update(cx, |c, cx| c.set_flow_phase(Some(phase), cx));
            let realtime = self
                .sim
                .as_ref()
                .map(|s| s.is_real_time_running())
                .unwrap_or(false);
            let tick_ms = if realtime { 4 } else { SIM_TICK_MS };
            if now.duration_since(self.last_sim_tick) >= Duration::from_millis(tick_ms) {
                let elapsed = now.duration_since(self.last_sim_tick);
                self.last_sim_tick = now;
                if let Some(sim) = &mut self.sim {
                    if sim.is_real_time_running() {
                        sim.poll_real_time();
                    } else if sim.has_async_clock() {
                        sim.tick_async(elapsed);
                    } else {
                        sim.tick(4);
                    }
                }
                self.refresh_canvas_levels(cx);
                self.refresh_data_views(cx);
                self.sync_fsm_running(cx);
                if let Some(v) = &self.periph_view {
                    let probes = self
                        .sim
                        .as_ref()
                        .map(|s| probe_rows_from_model(s.model()))
                        .unwrap_or_default();
                    v.update(cx, |v, cx| {
                        v.refresh(cx);
                        v.set_probe_rows(probes, cx);
                    });
                }
            }
            window.request_animation_frame();
        } else {
            self.run_transition = None;
            self.canvas.update(cx, |c, cx| c.set_flow_phase(None, cx));
        }
        if let Some(t0) = self.run_transition {
            if t0.elapsed() >= Duration::from_millis(420) {
                self.run_transition = None;
            } else {
                window.request_animation_frame();
            }
        }
        if let Some(a) = &self.lib_toggle {
            if a.started.elapsed() >= Duration::from_millis(LIB_TOGGLE_MS as u64) {
                self.lib_toggle = None;
            } else {
                window.request_animation_frame();
            }
        }

        if self.toasts.is_animating(Instant::now()) || self.toasts.current().is_some() {
            self.toasts.tick(Instant::now());
            window.request_animation_frame();
        }
        if self.update_rx.is_some() {
            self.poll_update(cx);
            window.request_animation_frame();
        }

        if self.view_mode == ViewMode::Waveform {
            let snap = self.sim.as_ref().and_then(|s| s.recorder_snapshot());
            let version = snap.as_ref().map(|s| s.version()).unwrap_or(0);
            if version != self.wave_snapshot_version {
                self.wave_snapshot_version = version;
                match snap {
                    Some(snap) => self.wave_view.update(cx, |v, cx| v.set_snapshot(&snap, cx)),
                    None => self.wave_view.update(cx, |v, cx| v.clear(cx)),
                }
            }
        }

        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let tk = &theme.tokens;

        let want_backdrop = if theme.meta.backdrop == WindowBackdrop::Blurred {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        };
        if self.applied_backdrop != Some(want_backdrop) {
            window.set_background_appearance(want_backdrop);
            self.applied_backdrop = Some(want_backdrop);
        }

        let mut root = div()
            .id("shell-root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .text_color(tk.ink)
            .font(ui_font(&theme))
            .track_focus(&self.focus_handle(cx))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_drop(cx.listener(Self::on_drop_files))
            .child(skin::ambient_backdrop(&theme));
        if self.demo_mode {
            root = root.child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .size_full()
                    .p(px(theme.radii.sm))
                    .child(self.render_center(cx)),
            );
        } else {
            root = root.child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .size_full()
                    .child(self.render_titlebar(window, cx))
                    .child(self.render_tabbar(cx))
                    .child(self.render_toolbar(cx))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .w_full()
                            .min_h(px(0.))
                            .gap(px(theme.radii.md))
                            .px(px(theme.radii.md))
                            .pb(px(theme.radii.md))
                            .child(self.render_left_panel(cx))
                            .child(self.render_center(cx))
                            .child(self.render_right_panel(cx)),
                    )
                    .child(self.render_statusbar(cx)),
            );
        }

        if let Some(idx) = self.open_menu
            && let Some(menu) = self.render_menu_dropdown(idx, cx)
        {
            root = root.child(menu);
        }
        if self.toolchain_open && self.toolchain_menu.is_some() {
            root = root.child(self.render_toolchain_dropdown(cx));
        }

        // Overlays (painted last, above everything else).
        let mut overlays: Vec<gpui::AnyElement> = Vec::new();
        let seq = self.overlay_seq;
        if let Some(d) = &self.palette_dialog {
            let anim = skin::fade_slide_in(
                div().child(d.clone()),
                hover_key(&format!("palette-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, false).pt(px(92.0)).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(d) = &self.settings_dialog {
            let anim = skin::fade_slide_in(
                div().child(d.clone()),
                hover_key(&format!("settings-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(d) = &self.shortcuts_dialog {
            let anim = skin::fade_slide_in(
                div().child(d.clone()),
                hover_key(&format!("shortcuts-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(d) = &self.about_dialog {
            let anim = skin::fade_slide_in(
                div().child(d.clone()),
                hover_key(&format!("about-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.fsm_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("fsm-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.hdl_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("hdl-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.truth_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("truth-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.analysis_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("analysis-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.data_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("data-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.attr_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("attr-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.plugin_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("plugin-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.help_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("help-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.expr_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("expr-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.test_editor_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("test-editor-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.test_runner_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("test-runner-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.periph_view {
            overlays.push(div().occlude().child(v.clone()).into_any_element());
        }
        if let Some(v) = &self.shape_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("shape-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.generic_dialog {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("generic-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.tutorial_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("tutorial-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(d) = &self.export_dialog {
            let anim = skin::fade_slide_in(
                div().child(d.clone()),
                hover_key(&format!("export-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(d) = &self.error_dialog {
            let anim = skin::fade_slide_in(
                div().child(d.clone()),
                hover_key(&format!("error-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(d) = &self.prompt_dialog {
            let anim = skin::fade_slide_in(
                div().child(d.clone()),
                hover_key(&format!("prompt-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        for (key, element) in [
            (
                "item-picker",
                self.item_picker
                    .as_ref()
                    .map(|v| v.clone().into_any_element()),
            ),
            (
                "circuit-props",
                self.circuit_props_dialog
                    .as_ref()
                    .map(|v| v.clone().into_any_element()),
            ),
            (
                "atf-dialog",
                self.atf_dialog
                    .as_ref()
                    .map(|v| v.clone().into_any_element()),
            ),
            (
                "optimizer-dialog",
                self.optimizer_dialog
                    .as_ref()
                    .map(|v| v.clone().into_any_element()),
            ),
        ] {
            if let Some(element) = element {
                let anim = skin::fade_slide_in(
                    div().child(element),
                    hover_key(&format!("{key}-anim-{seq}")),
                    160,
                    10.0,
                );
                let panel = overlay_scrim(&theme, true).child(anim);
                overlays.push(
                    skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                        .into_any_element(),
                );
            }
        }
        if let Some(v) = &self.data_table_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("data-table-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.graph_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("graph-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.stats_view {
            let anim = skin::fade_slide_in(
                div().child(v.clone()),
                hover_key(&format!("stats-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(v) = &self.find_panel {
            let top =
                theme.layout.titlebar + theme.layout.tabbar + theme.layout.toolbar + theme.sizes.sm;
            let panel = div()
                .id("find-panel")
                .absolute()
                .top(px(top))
                .right(px(theme.sizes.lg))
                .occlude()
                .child(v.clone());
            overlays.push(panel.into_any_element());
        }
        if self.confirm_close {
            let anim = skin::fade_slide_in(
                div().child(self.render_confirm_close(cx)),
                hover_key(&format!("confirm-anim-{seq}")),
                160,
                10.0,
            );
            let panel = overlay_scrim(&theme, true).child(anim);
            overlays.push(
                skin::fade_in(panel, hover_key(&format!("scrim-anim-{seq}")), 120)
                    .into_any_element(),
            );
        }
        if let Some(toast) = self.toasts.current().cloned() {
            let toast_base = theme.layout.status + theme.sizes.lg;
            let toast_id = hover_key(&format!("toast-{}", toast.message));
            let toast_inner = div()
                .with_animation(
                    toast_id,
                    gpui::Animation::new(Duration::from_millis(220))
                        .with_easing(gpui::ease_out_quint()),
                    move |el, t| el.opacity(t).mt(px(10.0 * (1.0 - t))),
                )
                .child(toast_box(&theme, &toast, lang));
            let toast_view = div()
                .absolute()
                .right(px(theme.sizes.lg))
                .bottom(px(toast_base))
                .occlude()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        let undo = this
                            .toasts
                            .current()
                            .map(|t| t.action == ToastAction::Undo)
                            .unwrap_or(false);
                        this.toasts.dismiss();
                        if undo && this.doc.can_undo() {
                            this.doc.undo();
                            this.after_doc_edit(cx);
                        }
                        cx.notify();
                    }),
                )
                .child(toast_inner);
            overlays.push(toast_view.into_any_element());
        }
        for o in overlays {
            root = root.child(o);
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favorite_slot_maps_digit_keys() {
        assert_eq!(favorite_slot("0"), Some(0));
        assert_eq!(favorite_slot("1"), Some(1));
        assert_eq!(favorite_slot("9"), Some(9));
        assert_eq!(favorite_slot("a"), None);
        assert_eq!(favorite_slot("10"), None);
    }

    #[test]
    fn data_editor_accepts_memory_elements_only() {
        for name in [
            "ROM",
            "ROMDualPort",
            "EEPROM",
            "EEPROMDualPort",
            "RAMDualPort",
            "RAMSinglePort",
            "RAMSinglePortSel",
            "RAMAsync",
            "BlockRAMDualPort",
            "RAMDualAccess",
            "RegisterFile",
            "LookUpTable",
        ] {
            assert!(is_data_editor_element(name), "{name}");
        }
        for name in ["And", "Or", "In", "Out", "Clock", "D_FF"] {
            assert!(!is_data_editor_element(name), "{name}");
        }
    }

    #[test]
    fn canvas_input_blocked_while_overlay_or_menu_open() {
        assert!(!canvas_input_blocked(false, false, false));
        assert!(canvas_input_blocked(true, false, false));
        assert!(canvas_input_blocked(false, true, false));
        assert!(canvas_input_blocked(false, false, true));
        assert!(canvas_input_blocked(true, true, true));
    }

    type TestWire = ((i64, i64), (i64, i64));

    fn audit_circuit(elements: &[(&str, (i64, i64))], wires: &[TestWire]) -> CircuitData {
        let mut xml = String::from("<circuit><version>1</version><attributes/><visualElements>");
        for (name, (x, y)) in elements {
            xml.push_str(&format!(
                "<visualElement><elementName>{name}</elementName><elementAttributes/><pos x=\"{x}\" y=\"{y}\"/></visualElement>"
            ));
        }
        xml.push_str("</visualElements><wires>");
        for ((x1, y1), (x2, y2)) in wires {
            xml.push_str(&format!(
                "<wire><p1 x=\"{x1}\" y=\"{y1}\"/><p2 x=\"{x2}\" y=\"{y2}\"/></wire>"
            ));
        }
        xml.push_str("</wires></circuit>");
        SchematicDocument::from_xml(&xml).unwrap().circuit().clone()
    }

    #[test]
    fn partial_circuit_keeps_selected_elements_and_attached_wires() {
        let library = build_sim_library(None, &[]);
        let base = audit_circuit(&[("In", (0, 0)), ("And", (100, 0)), ("Out", (200, 0))], &[]);
        let scene = build_scene(&base, &library);
        let pin = |idx: usize, n: usize| {
            let el = scene.element_by_index(idx).unwrap();
            let p = el.pins[n].pos;
            (p.0, p.1)
        };
        let w1 = (pin(0, 0), pin(1, 0));
        let w2 = (pin(1, 1), pin(2, 0));
        let circuit = audit_circuit(
            &[("In", (0, 0)), ("And", (100, 0)), ("Out", (200, 0))],
            &[w1, w2],
        );

        assert!(partial_circuit(&circuit, &library, &[]).is_none());

        let (partial, elements, wires) = partial_circuit(&circuit, &library, &[1]).unwrap();
        assert_eq!(elements, vec![1]);
        assert_eq!(partial.elements.len(), 1);
        assert_eq!(partial.elements[0].element_name, "And");
        assert_eq!(wires.len(), 2);
        assert_eq!(partial.wires.len(), 2);

        let (partial, elements, wires) = partial_circuit(&circuit, &library, &[0]).unwrap();
        assert_eq!(elements, vec![0]);
        assert_eq!(partial.elements.len(), 1);
        assert_eq!(wires, vec![0]);

        let (partial, elements, wires) = partial_circuit(&circuit, &library, &[0, 2]).unwrap();
        assert_eq!(elements, vec![0, 2]);
        assert_eq!(partial.elements.len(), 2);
        assert_eq!(wires, vec![0, 1]);
    }

    #[test]
    fn status_note_localizes_wire_error() {
        let en = localize_status_note(
            Language::En,
            "No output connected to a wire (wire). The state of the wire is undefined.",
        );
        assert!(en.starts_with("No output connected to a wire"));
        let zh = localize_status_note(
            Language::Zh,
            "No output connected to a wire (wire). The state of the wire is undefined.",
        );
        assert!(zh.contains("未连接到任何输出"));
        assert_eq!(localize_status_note(Language::En, "other"), "other");
    }
}
