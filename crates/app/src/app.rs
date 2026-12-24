//! Main GPUI shell for Digital-RS (M1 schematic editor).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use digital_components::pins::{custom_element_pins, element_pins, subcircuit_ports};
use digital_core::attrs::AttrValue;
use digital_formats::CircuitData;
use digital_formats::library::Library;
use digital_rs::canvas::{CanvasEvent, CanvasTool, SchematicCanvas};
use digital_rs::commands::{CommandId, FocusContext, MENUS, MenuEntry, shortcut_command};
use digital_rs::dialogs::{
    AboutDialog, AboutDialogEvent, CommandPaletteDialog, PaletteDialogEvent, SettingsDialog,
    SettingsDialogEvent, ShortcutsDialog, ShortcutsDialogEvent, toast_box,
};
use digital_rs::document::{ClipboardFragment, SchematicDocument};
use digital_rs::library::{
    DefaultAttr, LibraryCircuit, default_attributes, default_library_dirs, scan_library_dirs,
    search_builtins, search_circuits,
};
use digital_rs::palette_state::{PaletteAction, build_rows};
use digital_rs::simulation::{Simulation, level_u8};
use digital_rs::text_input::{TextInput, TextInputEvent};
use digital_rs::theme_fade::ThemeFade;
use digital_rs::theme_map::palette_from_tokens;
use digital_rs::toast::{Toast, ToastAction, ToastTone, Toasts};
use digital_scene::Schematic;
use digital_ui::config::{self, AppConfig, ThemeChoice};
use digital_ui::{Language, Theme, ThemeId, t, theme_spec};
use gpui::{
    App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, Render, SharedString, Stateful, Subscription, Window, WindowAppearance, div,
    prelude::*, px,
};

const SIM_TICK_MS: u64 = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewMode {
    Schematic,
    Waveform,
    Tests,
}

impl ViewMode {
    fn label_key(self) -> &'static str {
        match self {
            ViewMode::Schematic => "toolbar.schematic",
            ViewMode::Waveform => "toolbar.waveform",
            ViewMode::Tests => "toolbar.tests",
        }
    }
}

fn is_dark_window(window: &Window) -> bool {
    matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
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
    Schematic::from_circuit_with(circuit, |el| {
        if el.element_name.ends_with(".dig") || element_pins(el).is_err() {
            let child = {
                let mut map = cache.borrow_mut();
                if let Some(entry) = map.get(&el.element_name) {
                    entry.clone()
                } else {
                    let loaded = library.load(&el.element_name).ok();
                    map.insert(el.element_name.clone(), loaded.clone());
                    loaded
                }
            }?;
            let ports = subcircuit_ports(&child).ok()?;
            custom_element_pins(el, &child, &ports).ok()
        } else {
            None
        }
    })
}

fn default_attr_to_value(a: &DefaultAttr) -> AttrValue {
    match a {
        DefaultAttr::Text(s) => AttrValue::Text(s.clone()),
        DefaultAttr::Int(i) => AttrValue::Text(i.to_string()),
    }
}

fn hex_file_to_data(text: &str) -> String {
    let mut tokens = Vec::new();
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or("").trim();
        if line.is_empty() || line.eq_ignore_ascii_case("v2.0 raw") {
            continue;
        }
        for tok in line.split_whitespace() {
            if let Some((count, val)) = tok.split_once('*') {
                if let (Ok(n), Ok(v)) = (count.parse::<usize>(), u32::from_str_radix(val, 16)) {
                    for _ in 0..n.min(65536) {
                        tokens.push(format!("{v:x}"));
                    }
                }
            } else {
                tokens.push(tok.to_string());
            }
        }
    }
    tokens.join(",")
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

fn button_base(id: impl Into<ElementId>, theme: &Theme, accent: bool) -> Stateful<Div> {
    let tokens = &theme.tokens;
    let (bg, fg, border, hover_bg) = if accent {
        (
            tokens.accent,
            tokens.accent_ink,
            tokens.accent,
            tokens.accent,
        )
    } else {
        (tokens.raised, tokens.ink, tokens.line_control, tokens.hover)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .h(px(theme.layout.control))
        .px(px(theme.sizes.sm))
        .rounded(px(theme.radii.sm))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .text_size(px(theme.sizes.sm))
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg))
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
        .px(px(theme.sizes.sm))
        .py(px(theme.sizes.xs))
        .border_b_1()
        .border_color(theme.tokens.line)
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(theme.tokens.ink3)
                .child(label),
        )
        .child(
            div()
                .text_size(px(theme.sizes.sm))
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
        .px(px(theme.sizes.sm))
        .bg(theme.tokens.surface)
        .border_b_1()
        .border_color(theme.tokens.line)
        .child(
            div()
                .text_size(px(theme.sizes.sm))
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
        .when(!centered, |d| d.items_start())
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
    last_sim_tick: Instant,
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
    extra_lib_dirs: Vec<PathBuf>,
    view_mode: ViewMode,
    left_visible: bool,
    right_visible: bool,
    open_menu: Option<usize>,
    theme_menu_open: bool,
    palette_dialog: Option<Entity<CommandPaletteDialog>>,
    settings_dialog: Option<Entity<SettingsDialog>>,
    shortcuts_dialog: Option<Entity<ShortcutsDialog>>,
    about_dialog: Option<Entity<AboutDialog>>,
    toasts: Toasts,
    status_note: Option<String>,
    pending_palette_command: Option<CommandId>,
    pending_open_path: Option<PathBuf>,
    palette_needs_focus: bool,
    _subscriptions: Vec<Subscription>,
}

impl Shell {
    pub fn new(
        initial_path: Option<PathBuf>,
        extra_lib_dirs: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let config = config::load();
        let lang = config.language;
        let system_dark = is_dark_window(window);
        let initial_theme = config.theme.resolve(system_dark);
        Theme::init(cx, initial_theme);
        let theme_fade = ThemeFade::new(initial_theme);

        let doc = initial_path
            .as_ref()
            .and_then(|p| SchematicDocument::open(p).ok())
            .unwrap_or_else(SchematicDocument::new_empty);
        let mut cfg = config;
        if let Some(p) = doc.path.clone() {
            cfg.add_recent(&p);
            let _ = config::save(&cfg);
        }

        let sim_library = build_sim_library(doc.path.as_deref(), &extra_lib_dirs);
        let library_circuits = scan_library_dirs(&default_library_dirs(doc.path.as_deref()));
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

        let left_visible = cfg.left_panel;
        let right_visible = cfg.right_panel;
        let theme_choice = cfg.theme;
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
            last_sim_tick: Instant::now(),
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
            extra_lib_dirs,
            view_mode: ViewMode::Schematic,
            left_visible,
            right_visible,
            open_menu: None,
            theme_menu_open: false,
            palette_dialog: None,
            settings_dialog: None,
            shortcuts_dialog: None,
            about_dialog: None,
            toasts: Toasts::new(),
            status_note: None,
            pending_palette_command: None,
            pending_open_path: None,
            palette_needs_focus: false,
            _subscriptions: subs,
        };
        shell.apply_canvas_grid(cx);
        shell.sync_label_input(cx);
        let handle = shell.canvas.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        shell
    }

    fn show_toast(&mut self, msg: impl Into<String>, tone: ToastTone, cx: &mut Context<Self>) {
        self.toasts
            .show(Toast::new(msg.into(), tone, Instant::now()));
        cx.notify();
    }

    fn apply_canvas_grid(&self, cx: &mut Context<Self>) {
        let show = self.config.show_grid;
        self.canvas
            .update(cx, |c, cx| c.set_show_grid(show, true, cx));
    }

    fn wire_levels(&self) -> Vec<Option<u8>> {
        self.sim
            .as_ref()
            .map(|s| {
                s.wire_states()
                    .into_iter()
                    .map(|w| w.map(level_u8))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn refresh_canvas_levels(&mut self, cx: &mut Context<Self>) {
        let levels = self.wire_levels();
        self.canvas
            .update(cx, |c, cx| c.set_wire_levels(levels, cx));
    }

    fn rebuild_sim(&mut self, cx: &mut Context<Self>) {
        match Simulation::new(self.doc.circuit(), &self.sim_library) {
            Ok(sim) => self.sim = Some(sim),
            Err(err) => {
                self.status_note = Some(err);
                self.sim = None;
            }
        }
        self.refresh_canvas_levels(cx);
    }

    fn after_doc_edit(&mut self, cx: &mut Context<Self>) {
        self.rebuild_sim(cx);
        let scene = build_scene(self.doc.circuit(), &self.sim_library);
        self.canvas.update(cx, |c, cx| c.set_scene(scene, cx));
        self.label_input_for = None;
        self.label_dirty = false;
        self.sync_label_input(cx);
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
            let _ = self.doc.set_element_label(idx, &text);
            self.after_doc_edit(cx);
        }
        cx.notify();
    }

    fn open_document_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        match SchematicDocument::open(path) {
            Ok(doc) => {
                self.doc = doc;
                self.selected_elements.clear();
                self.selected_wires.clear();
                self.config.add_recent(path);
                let _ = config::save(&self.config);
                self.sim_library =
                    build_sim_library(self.doc.path.as_deref(), &self.extra_lib_dirs);
                self.library_circuits =
                    scan_library_dirs(&default_library_dirs(self.doc.path.as_deref()));
                self.tool = CanvasTool::Select;
                self.rebuild_sim(cx);
                let scene = build_scene(self.doc.circuit(), &self.sim_library);
                self.canvas.update(cx, |c, cx| {
                    c.set_tool(CanvasTool::Select, cx);
                    c.set_scene(scene, cx);
                    c.fit(cx);
                    c.set_selection(Vec::new(), Vec::new(), cx);
                });
                self.sync_label_input(cx);
                self.show_toast(t(self.lang, "toast.opened"), ToastTone::Ok, cx);
            }
            Err(e) => {
                self.status_note = Some(e);
                self.show_toast(t(self.lang, "error.open_failed"), ToastTone::Err, cx);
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
                Err(_) => {
                    self.show_toast(t(self.lang, "error.save_failed"), ToastTone::Err, cx);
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
        self.palette_dialog.is_some()
            || self.settings_dialog.is_some()
            || self.shortcuts_dialog.is_some()
            || self.about_dialog.is_some()
    }

    fn close_overlays(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette_dialog = None;
        self.settings_dialog = None;
        self.shortcuts_dialog = None;
        self.about_dialog = None;
        self.open_menu = None;
        self.theme_menu_open = false;
        self.focus_canvas(window, cx);
        cx.notify();
    }

    fn open_palette(&mut self, cx: &mut Context<Self>) {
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

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.palette_dialog = None;
        self.shortcuts_dialog = None;
        self.about_dialog = None;
        let active = Theme::of(cx).id;
        let lang = self.lang;
        let choice = self.theme_choice;
        let show_grid = self.config.show_grid;
        let reduce_motion = cx.reduce_motion();
        let dlg =
            cx.new(|cx| SettingsDialog::new(choice, active, lang, show_grid, reduce_motion, cx));
        let sub = cx.subscribe(
            &dlg,
            |this: &mut Self, _d, ev: &SettingsDialogEvent, cx| match ev {
                SettingsDialogEvent::Close => {
                    this.settings_dialog = None;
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
            },
        );
        self._subscriptions.push(sub);
        self.settings_dialog = Some(dlg);
        cx.notify();
    }

    fn refresh_settings_state(&mut self, cx: &mut Context<Self>) {
        let active = Theme::of(cx).id;
        let choice = self.theme_choice;
        let lang = self.lang;
        let show_grid = self.config.show_grid;
        let reduce = cx.reduce_motion();
        if let Some(d) = &self.settings_dialog {
            d.update(cx, |d, cx| {
                d.update_state(choice, active, lang, show_grid, reduce, cx);
            });
        }
    }

    fn open_shortcuts(&mut self, cx: &mut Context<Self>) {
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
        let target = choice.resolve(self.system_dark);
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
        self.show_toast(t(self.lang, "toast.theme"), ToastTone::Info, cx);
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
        self.refresh_settings_state(cx);
        self.show_toast(t(self.lang, "toast.language"), ToastTone::Info, cx);
        cx.notify();
    }

    fn handle_palette_action(&mut self, action: PaletteAction, cx: &mut Context<Self>) {
        self.palette_dialog = None;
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
        match ev {
            CanvasEvent::SelectionChanged { elements, wires } => {
                self.selected_elements = elements.clone();
                self.selected_wires = wires.clone();
                self.sync_label_input(cx);
            }
            CanvasEvent::MoveElements { indices, dx, dy } => {
                if self.doc.move_elements(indices, *dx, *dy).is_ok() {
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
            CanvasEvent::PlaceAt { x, y } => {
                if let CanvasTool::Place(name) = self.tool.clone() {
                    self.place_element_at(&name, (*x, *y), cx);
                }
            }
            CanvasEvent::CancelMode => {
                self.set_tool(CanvasTool::Select, cx);
            }
        }
        cx.notify();
    }

    fn place_element_at(&mut self, name: &str, pos: (i64, i64), cx: &mut Context<Self>) {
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
        self.selected_elements = vec![idx];
        self.selected_wires.clear();
        self.canvas.update(cx, |c, cx| {
            c.set_selection(vec![idx], Vec::new(), cx);
        });
        self.after_doc_edit(cx);
    }

    fn toggle_sim_input(&mut self, element_index: usize, cx: &mut Context<Self>) {
        if self.sim.is_none() {
            self.rebuild_sim(cx);
        }
        if let Some(sim) = &mut self.sim
            && let Err(err) = sim.toggle_input(element_index)
        {
            self.status_note = Some(err);
        }
        self.refresh_canvas_levels(cx);
        cx.notify();
    }

    fn delete_selection(&mut self, cx: &mut Context<Self>) {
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
        self.clipboard = Some(self.doc.copy_selection(&self.selected_elements));
        if cut {
            let _ = self.doc.remove_elements(&self.selected_elements);
            self.selected_elements.clear();
            self.after_doc_edit(cx);
        }
        self.show_toast(t(self.lang, "toast.copied"), ToastTone::Ok, cx);
    }

    fn rotate_selection(&mut self, cx: &mut Context<Self>) {
        let indices = self.selected_elements.clone();
        for idx in indices {
            let cur = self
                .doc
                .circuit()
                .elements
                .get(idx)
                .map(|e| e.attributes.rotation())
                .unwrap_or(0);
            let next = (cur + 1).rem_euclid(4);
            let _ =
                self.doc
                    .set_element_attribute(idx, "rotation", AttrValue::Text(next.to_string()));
        }
        self.after_doc_edit(cx);
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let modifiers = ks.modifiers;
        let ctrl = modifiers.control || modifiers.platform;

        if key == "escape" && self.any_overlay_open() {
            cx.stop_propagation();
            self.close_overlays(window, cx);
            return;
        }
        if self.any_overlay_open() {
            return;
        }

        let input_focused = self.label_input.read(cx).is_focused(window)
            || self.search_input.read(cx).is_focused(window);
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

        if let Some(cmd) = shortcut_command(key, ctrl, modifiers.shift, modifiers.alt, focus) {
            cx.stop_propagation();
            self.execute_command(cmd, window, cx);
        }
    }

    fn toggle_sim_run(&mut self, cx: &mut Context<Self>) {
        if self.sim.is_none() {
            self.rebuild_sim(cx);
        }
        if let Some(sim) = &mut self.sim {
            sim.toggle_run();
            if sim.is_running() {
                self.show_toast(t(self.lang, "toast.sim_started"), ToastTone::Ok, cx);
            } else {
                self.show_toast(t(self.lang, "toast.sim_stopped"), ToastTone::Info, cx);
            }
        }
        cx.notify();
    }

    fn execute_command(&mut self, cmd: CommandId, window: &mut Window, cx: &mut Context<Self>) {
        self.open_menu = None;
        self.theme_menu_open = false;
        use CommandId as C;
        match cmd {
            C::New => {
                if self.ensure_saved(window, cx) {
                    self.doc = SchematicDocument::new_empty();
                    self.selected_elements.clear();
                    self.selected_wires.clear();
                    self.sim_library = build_sim_library(None, &self.extra_lib_dirs);
                    self.library_circuits = scan_library_dirs(&default_library_dirs(None));
                    self.after_doc_edit(cx);
                    self.canvas.update(cx, |c, cx| c.fit(cx));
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
                if self.ensure_saved(window, cx) {
                    cx.quit();
                }
            }
            C::Undo => {
                if self.doc.undo() {
                    self.after_doc_edit(cx);
                    self.show_toast(t(self.lang, "toast.undo"), ToastTone::Info, cx);
                }
            }
            C::Redo => {
                if self.doc.redo() {
                    self.after_doc_edit(cx);
                    self.show_toast(t(self.lang, "toast.redo"), ToastTone::Info, cx);
                }
            }
            C::Cut => self.copy_selection(true, cx),
            C::Copy => self.copy_selection(false, cx),
            C::Paste => {
                if let Some(frag) = self.clipboard.clone() {
                    let indices = self.doc.paste(&frag, (20, 20));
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
            C::Duplicate => {
                if !self.selected_elements.is_empty() {
                    let indices = self.doc.duplicate(&self.selected_elements);
                    self.selected_elements = indices.clone();
                    self.canvas.update(cx, |c, cx| {
                        c.set_selection(indices, Vec::new(), cx);
                    });
                    self.after_doc_edit(cx);
                }
            }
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
            C::Find => {
                self.left_visible = true;
                self.config.left_panel = true;
                let h = self.search_input.read(cx).focus_handle(cx);
                window.focus(&h, cx);
            }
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
            C::ViewSchematic => self.view_mode = ViewMode::Schematic,
            C::ViewWaveform => self.view_mode = ViewMode::Waveform,
            C::ViewTests => self.view_mode = ViewMode::Tests,
            C::ToolSelect => self.set_tool(CanvasTool::Select, cx),
            C::ToolWire => self.set_tool(CanvasTool::Wire, cx),
            C::ToolLabel | C::PipetteCopy | C::PipetteReplace => {
                self.left_visible = true;
                let h = self.search_input.read(cx).focus_handle(cx);
                window.focus(&h, cx);
            }
            C::WireModeRect | C::WireModeDiag => {
                self.set_tool(CanvasTool::Wire, cx);
            }
            C::Rotate => self.rotate_selection(cx),
            C::FlipWire => {
                if let Some(&wi) = self.selected_wires.first()
                    && let Some(w) = self.doc.circuit().wires.get(wi).copied()
                {
                    let _ = self.doc.update_wire_endpoints(wi, w.p2, w.p1);
                    self.after_doc_edit(cx);
                }
            }
            C::SplitWire => {
                if let Some(&wi) = self.selected_wires.first()
                    && let Some(w) = self.doc.circuit().wires.get(wi).copied()
                    && self.doc.remove_wires(&[wi]).is_ok()
                {
                    let mx = (w.p1.0 + w.p2.0) / 2;
                    let my = (w.p1.1 + w.p2.1) / 2;
                    self.doc.add_wire(w.p1, (mx, my));
                    self.doc.add_wire((mx, my), w.p2);
                    self.after_doc_edit(cx);
                }
            }
            C::PlaceTunnel => self.start_place("Tunnel".to_string(), cx),
            C::ProgramElement => {
                if let Some(&idx) = self.selected_elements.first()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Hex", &["hex", "txt"])
                        .pick_file()
                    && let Ok(text) = std::fs::read_to_string(&path)
                {
                    let data = hex_file_to_data(&text);
                    let _ = self
                        .doc
                        .set_element_attribute(idx, "Data", AttrValue::Text(data));
                    self.after_doc_edit(cx);
                }
            }
            C::Run => {
                if self.sim.is_none() {
                    self.rebuild_sim(cx);
                }
                if let Some(s) = &mut self.sim {
                    s.run();
                    self.show_toast(t(self.lang, "toast.sim_started"), ToastTone::Ok, cx);
                }
            }
            C::Stop => {
                if let Some(s) = &mut self.sim {
                    s.stop();
                    self.show_toast(t(self.lang, "toast.sim_stopped"), ToastTone::Info, cx);
                }
            }
            C::Step | C::ClockStep => {
                if self.sim.is_none() {
                    self.rebuild_sim(cx);
                }
                if let Some(s) = &mut self.sim {
                    s.step();
                }
                self.refresh_canvas_levels(cx);
            }
            C::ResetSim => {
                if let Some(s) = &mut self.sim {
                    let _ = s.reset();
                } else {
                    self.rebuild_sim(cx);
                }
                self.refresh_canvas_levels(cx);
            }
            C::CommandPalette => self.open_palette(cx),
            C::Settings => self.open_settings(cx),
            C::Shortcuts => self.open_shortcuts(cx),
            C::About => self.open_about(cx),
            C::SwitchLanguage => {
                let next = self.lang.toggled();
                self.set_language(next, cx);
            }
            C::ThemeSystem => self.set_theme_choice(ThemeChoice::System, cx),
            C::ThemeInkline => self.set_theme_choice(ThemeChoice::Inkline, cx),
            C::ThemeGraphite => self.set_theme_choice(ThemeChoice::Graphite, cx),
            C::ThemeBlueprint => self.set_theme_choice(ThemeChoice::Blueprint, cx),
            C::ThemePhosphor => self.set_theme_choice(ThemeChoice::Phosphor, cx),
        }
        cx.notify();
    }

    fn flush_pending_intents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(cmd) = self.pending_palette_command.take() {
            self.execute_command(cmd, window, cx);
        }
        if let Some(path) = self.pending_open_path.take() {
            self.open_document_path(&path, window, cx);
        }
    }

    // -----------------------------------------------------------------------
    // Layout pieces
    // -----------------------------------------------------------------------

    fn render_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let mut menus = div().flex().items_center().gap_1().flex_shrink_0();
        for (idx, m) in MENUS.iter().enumerate() {
            let label = t(lang, m.label_key);
            let active = self.open_menu == Some(idx);
            let mut item = div()
                .id(("menu-top", idx))
                .px(px(theme.sizes.sm))
                .py(px(theme.radii.xs))
                .rounded(px(theme.radii.sm))
                .text_size(px(theme.sizes.sm))
                .text_color(if active {
                    theme.tokens.accent
                } else {
                    theme.tokens.ink
                })
                .cursor_pointer()
                .hover(|s| s.bg(theme.tokens.hover));
            if active {
                item = item.bg(theme.tokens.accent_soft);
            }
            menus = menus.child(item.child(label).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this: &mut Self, _, _, cx| {
                    this.open_menu = if this.open_menu == Some(idx) {
                        None
                    } else {
                        Some(idx)
                    };
                    this.theme_menu_open = false;
                    cx.notify();
                }),
            ));
        }

        let theme_label = t(lang, theme_key_for(Theme::of(cx).id));
        let min_b = button_base("win-min", &theme, false)
            .w(px(theme.layout.control))
            .px(px(0.))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.minimize_window())
            .child("-");
        let zoom_b = button_base("win-zoom", &theme, false)
            .w(px(theme.layout.control))
            .px(px(0.))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.zoom_window())
            .child("[]");
        let close_b = button_base("win-close", &theme, false)
            .w(px(theme.layout.control))
            .px(px(0.))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.remove_window())
            .child("x");
        let _ = window;

        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(theme.layout.titlebar))
            .px(px(theme.sizes.sm))
            .gap_2()
            .bg(theme.tokens.surface)
            .border_b_1()
            .border_color(theme.tokens.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(px(theme.sizes.md))
                            .font_family(theme.fonts.display.clone())
                            .text_color(theme.tokens.accent)
                            .child(t(lang, "app.title")),
                    )
                    .child(menus),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        |ev: &gpui::MouseDownEvent, window, cx| {
                            if ev.click_count >= 2 {
                                window.titlebar_double_click();
                            } else {
                                window.start_window_move();
                            }
                            cx.stop_propagation();
                        },
                    )
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .text_color(theme.tokens.ink2)
                            .child(doc_title(&self.doc, lang)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        button_base("theme-switcher", &theme, false)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.theme_menu_open = !this.theme_menu_open;
                                    this.open_menu = None;
                                    cx.notify();
                                }),
                            )
                            .child(theme_label),
                    )
                    .child(
                        div()
                            .id("lang-switch")
                            .h(px(theme.layout.control))
                            .px_2()
                            .flex()
                            .items_center()
                            .rounded(px(theme.radii.sm))
                            .text_size(px(theme.sizes.sm))
                            .text_color(theme.tokens.ink2)
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.set_language(this.lang.toggled(), cx);
                                }),
                            )
                            .child(t(lang, "status.language")),
                    )
                    .child(min_b)
                    .child(zoom_b)
                    .child(close_b),
            )
    }

    fn render_menu_dropdown(&self, idx: usize, cx: &Context<Self>) -> Option<Div> {
        let menu = MENUS.get(idx)?;
        let theme = Theme::of(cx);
        let lang = self.lang;
        let left_px =
            theme.layout.left_panel * 0.35 + idx as f32 * (theme.layout.menu_width * 0.45);
        let mut col = div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(theme.layout.menu_width))
            .p(px(theme.radii.sm))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(theme.tokens.line_control)
            .bg(theme.tokens.overlay);
        for (row_i, entry) in menu.entries.iter().enumerate() {
            match entry {
                MenuEntry::Item(id) => {
                    let label = id.label(lang);
                    let hint = id.shortcut_label();
                    col = col.child(
                        div()
                            .id(("menu-item", row_i))
                            .flex()
                            .items_center()
                            .justify_between()
                            .h(px(theme.layout.row))
                            .px(px(theme.sizes.sm))
                            .rounded(px(theme.radii.sm))
                            .text_size(px(theme.sizes.sm))
                            .text_color(theme.tokens.ink)
                            .cursor_pointer()
                            .hover(|s| s.bg(theme.tokens.hover))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this: &mut Self, _, window, cx| {
                                    this.execute_command(*id, window, cx);
                                }),
                            )
                            .child(label)
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(theme.tokens.ink3)
                                    .child(hint),
                            ),
                    );
                }
                MenuEntry::Separator => {
                    col = col.child(div().h(px(1.)).mx_2().bg(theme.tokens.line));
                }
            }
        }
        Some(
            div()
                .absolute()
                .top(px(theme.layout.titlebar))
                .left(px(left_px))
                .child(col),
        )
    }

    fn render_theme_dropdown(&self, cx: &Context<Self>) -> Div {
        let theme = Theme::of(cx);
        let lang = self.lang;
        let mut col = div()
            .flex()
            .flex_col()
            .gap_1()
            .w(px(theme.layout.menu_width))
            .p(px(theme.radii.sm))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(theme.tokens.line_control)
            .bg(theme.tokens.overlay);
        let items = [
            (ThemeChoice::System, "settings.theme_system"),
            (ThemeChoice::Inkline, "theme.inkline"),
            (ThemeChoice::Graphite, "theme.graphite"),
            (ThemeChoice::Blueprint, "theme.blueprint"),
            (ThemeChoice::Phosphor, "theme.phosphor"),
        ];
        for (i, (choice, key)) in items.into_iter().enumerate() {
            let selected = self.theme_choice == choice;
            col = col.child(
                div()
                    .id(("theme-choice", i))
                    .h(px(theme.layout.row))
                    .px(px(theme.sizes.sm))
                    .flex()
                    .items_center()
                    .rounded(px(theme.radii.sm))
                    .bg(if selected {
                        theme.tokens.accent_soft
                    } else {
                        theme.tokens.overlay
                    })
                    .text_color(if selected {
                        theme.tokens.accent
                    } else {
                        theme.tokens.ink
                    })
                    .text_size(px(theme.sizes.sm))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.tokens.hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.theme_menu_open = false;
                            this.set_theme_choice(choice, cx);
                        }),
                    )
                    .child(t(lang, key)),
            );
        }
        div()
            .absolute()
            .top(px(theme.layout.titlebar))
            .right(px(theme.layout.control * 3.0 + theme.sizes.xl))
            .child(col)
    }

    fn render_tabbar(&self, cx: &Context<Self>) -> Div {
        let theme = Theme::of(cx);
        let lang = self.lang;
        div()
            .flex()
            .items_center()
            .w_full()
            .h(px(theme.layout.tabbar))
            .px(px(theme.sizes.sm))
            .bg(theme.tokens.surface)
            .border_b_1()
            .border_color(theme.tokens.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .h_full()
                    .px(px(theme.sizes.sm))
                    .border_b_2()
                    .border_color(theme.tokens.accent)
                    .text_size(px(theme.sizes.sm))
                    .text_color(theme.tokens.ink)
                    .child(doc_title(&self.doc, lang))
                    .child(
                        div()
                            .id("tab-close")
                            .px_1()
                            .text_color(theme.tokens.ink3)
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.execute_command(CommandId::Close, window, cx);
                                }),
                            )
                            .child("x"),
                    ),
            )
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;

        let cmd_btn = |id: &'static str, label: String, cid: CommandId, accent: bool| {
            button_base(id, &theme, accent)
                .child(label)
                .on_click(
                    cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                        this.execute_command(cid, window, cx);
                    }),
                )
        };

        let view_seg = div()
            .flex()
            .items_center()
            .gap_1()
            .p(px(theme.radii.xs))
            .rounded(px(theme.radii.md))
            .bg(theme.tokens.raised);
        let mut view_seg = view_seg;
        for mode in [ViewMode::Schematic, ViewMode::Waveform, ViewMode::Tests] {
            let active = self.view_mode == mode;
            let vid = match mode {
                ViewMode::Schematic => "view-schematic",
                ViewMode::Waveform => "view-waveform",
                ViewMode::Tests => "view-tests",
            };
            view_seg = view_seg.child(
                button_base(vid, &theme, active)
                    .border_0()
                    .child(t(lang, mode.label_key()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.view_mode = mode;
                        cx.notify();
                    })),
            );
        }

        let sep = |theme: &Theme| {
            div()
                .w(px(1.))
                .h(px(theme.layout.control))
                .bg(theme.tokens.line)
                .mx_1()
        };

        let sim_running = self.sim.as_ref().map(|s| s.is_running()).unwrap_or(false);
        let zoom_pct = format!("{}%", (self.canvas.read(cx).zoom() * 100.0).round() as i32);

        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .w_full()
            .h(px(theme.layout.toolbar))
            .px(px(theme.sizes.sm))
            .bg(theme.tokens.surface)
            .border_b_1()
            .border_color(theme.tokens.line)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(cmd_btn(
                        "tb-open",
                        t(lang, "toolbar.open").to_string(),
                        CommandId::Open,
                        false,
                    ))
                    .child(cmd_btn(
                        "tb-save",
                        t(lang, "toolbar.save").to_string(),
                        CommandId::Save,
                        false,
                    ))
                    .child(sep(&theme))
                    .child(cmd_btn(
                        "tb-undo",
                        t(lang, "toolbar.undo").to_string(),
                        CommandId::Undo,
                        false,
                    ))
                    .child(cmd_btn(
                        "tb-redo",
                        t(lang, "toolbar.redo").to_string(),
                        CommandId::Redo,
                        false,
                    ))
                    .child(sep(&theme))
                    .child(cmd_btn(
                        "tb-select",
                        t(lang, "toolbar.select").to_string(),
                        CommandId::ToolSelect,
                        matches!(self.tool, CanvasTool::Select),
                    ))
                    .child(cmd_btn(
                        "tb-wire",
                        t(lang, "toolbar.wire").to_string(),
                        CommandId::ToolWire,
                        matches!(self.tool, CanvasTool::Wire),
                    ))
                    .child(cmd_btn(
                        "tb-rotate",
                        t(lang, "canvas.rotate").to_string(),
                        CommandId::Rotate,
                        false,
                    )),
            )
            .child(view_seg)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(cmd_btn(
                        "tb-run",
                        t(lang, "toolbar.run").to_string(),
                        CommandId::Run,
                        sim_running,
                    ))
                    .child(cmd_btn(
                        "tb-stop",
                        t(lang, "toolbar.stop").to_string(),
                        CommandId::Stop,
                        false,
                    ))
                    .child(cmd_btn(
                        "tb-step",
                        t(lang, "toolbar.step").to_string(),
                        CommandId::Step,
                        false,
                    ))
                    .child(cmd_btn(
                        "tb-reset",
                        t(lang, "toolbar.reset").to_string(),
                        CommandId::ResetSim,
                        false,
                    ))
                    .child(sep(&theme))
                    .child(cmd_btn(
                        "tb-zoom-out",
                        "-".to_string(),
                        CommandId::ZoomOut,
                        false,
                    ))
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(theme.tokens.ink2)
                            .min_w(px(theme.sizes.xxl * 1.4))
                            .text_center()
                            .child(zoom_pct),
                    )
                    .child(cmd_btn(
                        "tb-zoom-in",
                        "+".to_string(),
                        CommandId::ZoomIn,
                        false,
                    ))
                    .child(cmd_btn(
                        "tb-fit",
                        t(lang, "toolbar.fit").to_string(),
                        CommandId::Fit,
                        false,
                    )),
            )
    }

    fn render_left_panel(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let mut list = div().flex().flex_col().p(px(theme.sizes.xs)).gap_1();

        let query = self.library_query.trim();
        let builtin_hits = search_builtins(query);
        let circuit_hits = search_circuits(query, &self.library_circuits);
        let shown_builtins = builtin_hits
            .len()
            .min(if query.is_empty() { 18 } else { 24 });

        list = list.child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(theme.tokens.ink3)
                .px_2()
                .py_1()
                .child(format!(
                    "{} ({})",
                    t(lang, "panel.library_builtin"),
                    builtin_hits.len()
                )),
        );
        for (_, b) in builtin_hits.into_iter().take(shown_builtins) {
            let name = b.element_name;
            let selected = matches!(&self.tool, CanvasTool::Place(p) if p == name);
            list = list.child(library_row(
                b.label.to_string(),
                b.category.label(lang).to_string(),
                &theme,
                selected,
                name.to_string(),
                cx,
            ));
        }

        if !circuit_hits.is_empty() {
            list = list.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(theme.tokens.ink3)
                    .px_2()
                    .py_1()
                    .mt_2()
                    .child(format!(
                        "{} ({})",
                        t(lang, "panel.library_circuits"),
                        circuit_hits.len()
                    )),
            );
            for (_, idx) in circuit_hits.into_iter().take(16) {
                let Some(c) = self.library_circuits.get(idx) else {
                    continue;
                };
                let name = c.element_name.clone();
                let selected = matches!(&self.tool, CanvasTool::Place(p) if *p == name);
                list = list.child(library_row(
                    c.display_name.clone(),
                    c.element_name.clone(),
                    &theme,
                    selected,
                    name,
                    cx,
                ));
            }
        }

        div()
            .flex()
            .flex_col()
            .h_full()
            .w(px(theme.layout.left_panel))
            .flex_shrink_0()
            .bg(theme.tokens.bg)
            .border_r_1()
            .border_color(theme.tokens.line)
            .child(section_header(
                t(lang, "panel.library").to_string(),
                String::new(),
                &theme,
            ))
            .child(
                div()
                    .px(px(theme.sizes.sm))
                    .py(px(theme.sizes.xs))
                    .border_b_1()
                    .border_color(theme.tokens.line)
                    .child(self.search_input.clone()),
            )
            .child(list)
    }

    fn render_center(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let mut wrap = div()
            .relative()
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .overflow_hidden()
            .bg(theme.tokens.bg);

        match self.view_mode {
            ViewMode::Schematic => {
                wrap = wrap.child(self.canvas.clone()).child(
                    div()
                        .absolute()
                        .top(px(theme.sizes.sm))
                        .left(px(theme.sizes.sm))
                        .px(px(theme.sizes.sm))
                        .py(px(theme.radii.xs))
                        .rounded(px(theme.radii.md))
                        .bg(theme.tokens.surface)
                        .border_1()
                        .border_color(theme.tokens.line)
                        .text_size(px(theme.sizes.xs))
                        .text_color(theme.tokens.ink2)
                        .child(format!(
                            "{} · {}",
                            t(lang, "canvas.sheet_label"),
                            doc_title(&self.doc, lang)
                        )),
                );
            }
            ViewMode::Waveform => {
                wrap = wrap.child(
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(theme.sizes.lg))
                                .text_color(theme.tokens.ink)
                                .child(t(lang, "toolbar.waveform")),
                        )
                        .child(
                            div()
                                .text_size(px(theme.sizes.sm))
                                .text_color(theme.tokens.ink3)
                                .child(t(lang, "status.no_document")),
                        ),
                );
            }
            ViewMode::Tests => {
                let cases = self.doc.circuit().test_cases();
                let mut list = div().flex().flex_col().gap_1().p_2();
                for tc in cases.into_iter().take(40) {
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_3()
                            .py_1()
                            .rounded(px(theme.radii.sm))
                            .bg(theme.tokens.raised)
                            .text_size(px(theme.sizes.sm))
                            .text_color(theme.tokens.ink)
                            .child(tc.label)
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(theme.tokens.ink3)
                                    .child(if tc.enabled { "enabled" } else { "disabled" }),
                            ),
                    );
                }
                wrap = wrap.child(
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(section_header(
                            t(lang, "toolbar.tests").to_string(),
                            t(lang, "panel.field_count").to_string(),
                            &theme,
                        ))
                        .child(list),
                );
            }
        }
        wrap
    }

    fn render_right_panel(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let lang = self.lang;
        let mut body = div().flex().flex_col().gap_1().pb_2();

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
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p(px(theme.sizes.sm))
                        .child(
                            div()
                                .text_size(px(theme.sizes.xs))
                                .text_color(theme.tokens.ink3)
                                .child(t(lang, "panel.field_label")),
                        )
                        .child(self.label_input.clone())
                        .child(
                            div().flex().gap_1().child(
                                button_base("apply-label", &theme, true)
                                    .child(t(lang, "dialog.ok"))
                                    .on_click(cx.listener(
                                        |this: &mut Self, _: &ClickEvent, _window, cx| {
                                            let text =
                                                this.label_input.read(cx).content().to_string();
                                            this.apply_label_text(text, cx);
                                        },
                                    )),
                            ),
                        ),
                );

                if el.element_name == "In" {
                    let cur = self
                        .sim
                        .as_ref()
                        .and_then(|s| {
                            s.input_signals()
                                .into_iter()
                                .find(|(i, _, _, _)| *i == idx)
                                .map(|(_, _, v, _)| v)
                        })
                        .unwrap_or(0);
                    body = body.child(
                        div().px(px(theme.sizes.sm)).py_1().child(
                            button_base("toggle-insp-in", &theme, cur & 1 == 1)
                                .w_full()
                                .child(format!("{}: {}", t(lang, "panel.field_state"), cur & 1))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_sim_input(idx, cx);
                                })),
                        ),
                    );
                }

                if let Some(sim) = &self.sim {
                    let pins = sim.element_pin_snapshot(idx);
                    body = body.child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(theme.tokens.ink3)
                            .px(px(theme.sizes.sm))
                            .pt_2()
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
                        .py_2()
                        .text_size(px(theme.sizes.sm))
                        .text_color(theme.tokens.ink3)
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

            body = body.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(theme.tokens.ink3)
                    .px(px(theme.sizes.sm))
                    .pt_2()
                    .child(t(lang, "panel.sim_inputs")),
            );
            let inputs = self
                .sim
                .as_ref()
                .map(|s| s.input_signals())
                .unwrap_or_default();
            for (i, label, value, bits) in inputs.into_iter().take(12) {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(theme.sizes.sm))
                        .py_1()
                        .child(
                            div()
                                .text_size(px(theme.sizes.sm))
                                .text_color(theme.tokens.ink)
                                .child(if label.is_empty() {
                                    format!("#{i}")
                                } else {
                                    label
                                }),
                        )
                        .child(
                            button_base(("sim-in-btn", i), &theme, value != 0)
                                .h(px(theme.layout.row))
                                .child(format!("{}b: {}", bits, value))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_sim_input(i, cx);
                                })),
                        ),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .h_full()
            .w(px(theme.layout.right_panel))
            .flex_shrink_0()
            .bg(theme.tokens.bg)
            .border_l_1()
            .border_color(theme.tokens.line)
            .child(body)
    }

    fn render_statusbar(&self, cx: &Context<Self>) -> Div {
        let theme = Theme::of(cx);
        let lang = self.lang;
        let running = self.sim.as_ref().map(|s| s.is_running()).unwrap_or(false);
        let status_text = if self.doc.dirty {
            t(lang, "status.editing")
        } else if running {
            t(lang, "status.running")
        } else if self.sim.is_some() {
            t(lang, "status.stopped")
        } else {
            t(lang, "status.ready")
        };
        let status_msg = self
            .status_note
            .clone()
            .unwrap_or_else(|| status_text.to_string());

        div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .h(px(theme.layout.status))
            .px(px(theme.sizes.sm))
            .bg(theme.tokens.surface)
            .border_t_1()
            .border_color(theme.tokens.line)
            .text_size(px(theme.sizes.xs))
            .text_color(theme.tokens.ink2)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(status_msg)
                    .child(format!(
                        "{}: {}",
                        t(lang, "status.elements"),
                        self.doc.circuit().elements.len()
                    ))
                    .child(format!(
                        "{}: {}",
                        t(lang, "status.wires"),
                        self.doc.circuit().wires.len()
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(format!(
                        "{}: {}",
                        t(lang, "status.theme"),
                        t(lang, theme_key_for(Theme::of(cx).id))
                    ))
                    .child(format!(
                        "{}: {}",
                        t(lang, "status.language"),
                        self.lang.name()
                    )),
            )
    }
}

fn theme_key_for(id: ThemeId) -> &'static str {
    match id {
        ThemeId::Inkline => "theme.inkline",
        ThemeId::Graphite => "theme.graphite",
        ThemeId::Blueprint => "theme.blueprint",
        ThemeId::Phosphor => "theme.phosphor",
    }
}

fn library_row(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    theme: &Theme,
    selected: bool,
    element_name: String,
    cx: &mut Context<Shell>,
) -> Stateful<Div> {
    let title: SharedString = title.into();
    let detail: SharedString = detail.into();
    div()
        .id(SharedString::from(format!("lib-{element_name}")))
        .flex()
        .flex_col()
        .px_2()
        .py_1()
        .rounded(px(theme.radii.sm))
        .bg(if selected {
            theme.tokens.accent_soft
        } else {
            theme.tokens.bg
        })
        .cursor_pointer()
        .hover(|s| s.bg(theme.tokens.hover))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this: &mut Shell, _, _, cx| {
                this.start_place(element_name.clone(), cx);
            }),
        )
        .child(
            div()
                .text_size(px(theme.sizes.sm))
                .text_color(if selected {
                    theme.tokens.accent
                } else {
                    theme.tokens.ink
                })
                .child(title),
        )
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(theme.tokens.ink3)
                .child(detail),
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
        self.flush_pending_intents(window, cx);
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
        if self.sim.as_ref().map(|s| s.is_running()).unwrap_or(false) {
            let now = Instant::now();
            if now.duration_since(self.last_sim_tick) >= Duration::from_millis(SIM_TICK_MS) {
                self.last_sim_tick = now;
                if let Some(sim) = &mut self.sim {
                    sim.tick(4);
                }
                self.refresh_canvas_levels(cx);
            }
            window.request_animation_frame();
        }

        if self.toasts.is_animating(Instant::now()) || self.toasts.current().is_some() {
            self.toasts.tick(Instant::now());
            window.request_animation_frame();
        }

        let theme = Theme::of(cx).clone();
        let lang = self.lang;

        let mut root = div()
            .id("shell-root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(theme.tokens.bg)
            .text_color(theme.tokens.ink)
            .font_family(theme.fonts.ui.clone())
            .track_focus(&self.focus_handle(cx))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_titlebar(window, cx))
            .child(self.render_tabbar(cx))
            .child(self.render_toolbar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .w_full()
                    .min_h(px(0.))
                    .children(if self.left_visible {
                        Some(self.render_left_panel(cx))
                    } else {
                        None
                    })
                    .child(self.render_center(cx))
                    .children(if self.right_visible {
                        Some(self.render_right_panel(cx))
                    } else {
                        None
                    }),
            )
            .child(self.render_statusbar(cx));

        if let Some(idx) = self.open_menu
            && let Some(menu) = self.render_menu_dropdown(idx, cx)
        {
            root = root.child(menu);
        }
        if self.theme_menu_open {
            root = root.child(self.render_theme_dropdown(cx));
        }

        // Overlays (painted last, above everything else).
        let mut overlays: Vec<gpui::AnyElement> = Vec::new();
        if let Some(d) = &self.palette_dialog {
            let panel = overlay_scrim(&theme, false).pt(px(theme.layout.titlebar
                + theme.layout.tabbar
                + theme.layout.toolbar));
            overlays.push(panel.child(d.clone()).into_any_element());
        }
        if let Some(d) = &self.settings_dialog {
            overlays.push(
                overlay_scrim(&theme, true)
                    .child(d.clone())
                    .into_any_element(),
            );
        }
        if let Some(d) = &self.shortcuts_dialog {
            overlays.push(
                overlay_scrim(&theme, true)
                    .child(d.clone())
                    .into_any_element(),
            );
        }
        if let Some(d) = &self.about_dialog {
            overlays.push(
                overlay_scrim(&theme, true)
                    .child(d.clone())
                    .into_any_element(),
            );
        }
        if let Some(toast) = self.toasts.current().cloned() {
            let toast_view = div()
                .absolute()
                .right(px(theme.sizes.lg))
                .bottom(px(theme.layout.status + theme.sizes.lg))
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
                .child(toast_box(&theme, &toast, lang));
            overlays.push(toast_view.into_any_element());
        }
        for o in overlays {
            root = root.child(o);
        }
        root
    }
}
