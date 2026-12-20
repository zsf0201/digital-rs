//! Digital-RS — GPUI 0.3 canvas spike.
//!
//! Validates the riskiest assumptions of a pure-Rust rewrite of Hneemann's
//! Digital:
//!   1. A self-painted canvas can pan/zoom a 5,000-symbol + 5,000-wire scene
//!      at interactive frame rates (culling + LOD live in `crates/scene`).
//!   2. Crisp vector symbols and Chinese labels are rendered from the same
//!      draw list, and Chinese IME input works in the property inspector.
//!   3. Native file dialogs (`rfd`), system clipboard, keyboard shortcuts and
//!      undo/redo behave like a real desktop editor.
//!   4. The dark shell (toolbar, library, inspector, status bar) looks modern.

mod text_input;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, BorderStyle, Bounds, ClickEvent, ClipboardItem, Context, CursorStyle, Div,
    Entity, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, LineCap,
    LineJoin, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    PathBuilder, PathStyle, PinchEvent, Point, Pixels, Render, ScrollDelta, ScrollEvent,
    SharedString, Stateful, StatefulInteractiveElement, StrokeOptions, Styled, Subscription,
    TextAlign, TextRun, TitlebarOptions, Window, WindowBounds, WindowOptions, canvas, div, font,
    point, px, quad, rgba, size,
};
use gpui_platform::application;
use scene::{
    Camera, DrawList, Logic, PULSE_STATIC, Rect, Scene, Symbol, SymbolKind, Vec2, Wire,
};
use text_input::TextInput;

const FONT_UI: &str = "Microsoft YaHei UI";
const FONT_MONO: &str = "Consolas";

/// Optional event trace (set `DIGITAL_RS_TRACE=1`) used while validating the
/// spike's input handling.
fn trace(msg: impl std::fmt::Display) {
    if std::env::var_os("DIGITAL_RS_TRACE").is_some() {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "[trace] {msg}");
    }
}

// ---------------------------------------------------------------------------
// Cached canvas metrics shared between paint callbacks and event handlers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default, Debug)]
struct CanvasMetrics {
    origin_x: f32,
    origin_y: f32,
    width: f32,
    height: f32,
}

#[derive(Clone, Copy, Default)]
struct FrameInfo {
    visible_symbols: usize,
    visible_wires: usize,
    visible_labels: usize,
    simplified: bool,
    primitives: usize,
    build_ms: f32,
    paint_ms: f32,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct StatsKey {
    visible_symbols: usize,
    visible_wires: usize,
    visible_labels: usize,
    simplified: bool,
}

// ---------------------------------------------------------------------------
// Editing / history
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Edit {
    Move {
        indices: Vec<usize>,
        delta: Vec2,
    },
    Rename {
        index: usize,
        from: String,
        to: String,
    },
    Add {
        symbols: Vec<Symbol>,
    },
    Delete {
        /// Removed symbols with their original indices, sorted ascending.
        removed: Vec<(usize, Symbol)>,
    },
}

#[derive(Clone, Debug, Default)]
enum DragState {
    #[default]
    None,
    Pan {
        last: Vec2,
        button: MouseButton,
    },
    MoveSymbols {
        last_world: Vec2,
        indices: Vec<usize>,
        starts: Vec<Vec2>,
        moved: bool,
    },
    Rubber {
        start: Vec2,
        current: Vec2,
        additive: bool,
    },
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

struct DigitalApp {
    // View
    canvas_focus: gpui::FocusHandle,
    camera: Camera,
    scene: Scene,
    metrics: Rc<Cell<CanvasMetrics>>,
    frame_info: Rc<Cell<FrameInfo>>,
    announced: Rc<Cell<StatsKey>>,

    // Interaction
    drag: DragState,
    space_down: bool,
    animating: bool,
    tick: u32,
    anim_accum: f32,
    last_frame_at: Option<Instant>,
    fps: f32,

    // Inspector / IME text input
    label_input: Entity<TextInput>,
    syncing_input: bool,
    pending_rename: Option<(usize, String)>,
    _subscriptions: Vec<Subscription>,

    // Editing
    undo_stack: Vec<Edit>,
    redo_stack: Vec<Edit>,
    clipboard: Vec<Symbol>,
    paste_serial: u32,
    next_uid: u32,
    add_serial: u32,
    message: String,
}

impl DigitalApp {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let canvas_focus = cx.focus_handle();

        // 5,000 symbols + 5,000 wires, deterministic.
        let mut scene = Scene::generate_benchmark(5000, 5000);
        let demo_names = ["主控制器", "复位同步", "时钟分频", "使能锁存", "总线仲裁", "状态机"];
        for (i, name) in demo_names.iter().enumerate() {
            if let Some(sym) = scene.symbols.get_mut(i) {
                sym.name = (*name).to_owned();
            }
        }
        if let Some(first) = scene.symbols.first_mut() {
            first.selected = true;
        }

        // Frame the first four columns of the top rows so the selected
        // "主控制器" gate and the other Chinese demo labels are in view at
        // 100% zoom (crisp vector gates + text immediately visible).
        let camera = Camera {
            center: Vec2::new(500.0, 330.0),
            zoom: 1.0,
            viewport_w: 0.0,
            viewport_h: 0.0,
        };

        let label_input = cx.new(|cx| TextInput::new("输入标签，支持中文输入法…", cx));
        label_input.update(cx, |input, cx| input.set_content("主控制器", window, cx));

        // Live label editing: every committed text change renames the single
        // selected symbol on the canvas.
        let input_sub = cx.observe(&label_input, |this, input, cx| {
            if this.syncing_input {
                return;
            }
            let (composing, new_name) = {
                let input = input.read(cx);
                (input.is_composing(), input.content().to_owned())
            };
            if composing {
                return;
            }
            let Some(idx) = this.scene.single_selected() else {
                return;
            };
            if this.scene.symbols[idx].name == new_name {
                return;
            }
            if this.pending_rename.is_none() {
                this.pending_rename = Some((idx, this.scene.symbols[idx].name.clone()));
            }
            this.scene.symbols[idx].name = new_name;
            cx.notify();
        });

        // Commit an in-progress rename when the input loses focus.
        let input_focus = label_input.focus_handle(cx);
        let blur_sub = cx.on_blur(&input_focus, window, |this, _window, cx| {
            this.commit_pending_rename(cx);
        });

        window.focus(&canvas_focus, cx);

        Self {
            canvas_focus,
            camera,
            scene,
            metrics: Rc::new(Cell::new(CanvasMetrics::default())),
            frame_info: Rc::new(Cell::new(FrameInfo::default())),
            announced: Rc::new(Cell::new(StatsKey::default())),
            drag: DragState::None,
            space_down: false,
            animating: false,
            tick: 0,
            anim_accum: 0.0,
            last_frame_at: None,
            fps: 0.0,
            label_input,
            syncing_input: false,
            pending_rename: None,
            _subscriptions: vec![input_sub, blur_sub],
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            clipboard: Vec::new(),
            paste_serial: 0,
            next_uid: 5001,
            add_serial: 0,
            message: String::new(),
        }
    }

    // ----- helpers ---------------------------------------------------------

    fn sync_metrics(&mut self) {
        let m = self.metrics.get();
        if m.width > 1.0 && m.height > 1.0 {
            self.camera.viewport_w = m.width;
            self.camera.viewport_h = m.height;
        }
    }

    fn local_point(&self, p: Point<Pixels>) -> Vec2 {
        let m = self.metrics.get();
        Vec2::new(p.x.as_f32() - m.origin_x, p.y.as_f32() - m.origin_y)
    }

    fn rubber_world(&self) -> Option<(Vec2, Vec2)> {
        match &self.drag {
            DragState::Rubber { start, current, .. } => Some((*start, *current)),
            _ => None,
        }
    }

    fn selected_indices(&self) -> Vec<usize> {
        self.scene
            .symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| s.selected)
            .map(|(i, _)| i)
            .collect()
    }

    fn sync_label_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .scene
            .single_selected()
            .map(|i| self.scene.symbols[i].name.clone())
            .unwrap_or_default();
        self.syncing_input = true;
        self.label_input
            .update(cx, |input, cx| input.set_content(&text, window, cx));
        self.syncing_input = false;
    }

    fn commit_pending_rename(&mut self, _cx: &mut Context<Self>) {
        let Some((idx, old)) = self.pending_rename.take() else {
            return;
        };
        let Some(sym) = self.scene.symbols.get(idx) else {
            return;
        };
        if sym.name != old {
            self.undo_stack.push(Edit::Rename {
                index: idx,
                from: old,
                to: sym.name.clone(),
            });
            if self.undo_stack.len() > 512 {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
        }
    }

    fn push_edit(&mut self, edit: Edit) {
        self.undo_stack.push(edit);
        if self.undo_stack.len() > 512 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn apply_edit(&mut self, edit: &Edit) {
        match edit {
            Edit::Move { indices, delta } => {
                for &i in indices {
                    if let Some(s) = self.scene.symbols.get_mut(i) {
                        s.pos = s.pos.add(*delta);
                    }
                }
            }
            Edit::Rename { index, to, .. } => {
                if let Some(s) = self.scene.symbols.get_mut(*index) {
                    s.name = to.clone();
                }
            }
            Edit::Add { symbols } => {
                self.scene.symbols.extend(symbols.iter().cloned());
            }
            Edit::Delete { removed } => {
                for (idx, _) in removed.iter().rev() {
                    if *idx < self.scene.symbols.len() {
                        self.scene.symbols.remove(*idx);
                    }
                }
            }
        }
    }

    fn revert_edit(&mut self, edit: &Edit) {
        match edit {
            Edit::Move { indices, delta } => {
                for &i in indices {
                    if let Some(s) = self.scene.symbols.get_mut(i) {
                        s.pos = s.pos.sub(*delta);
                    }
                }
            }
            Edit::Rename { index, from, .. } => {
                if let Some(s) = self.scene.symbols.get_mut(*index) {
                    s.name = from.clone();
                }
            }
            Edit::Add { symbols } => {
                let new_len = self.scene.symbols.len().saturating_sub(symbols.len());
                self.scene.symbols.truncate(new_len);
            }
            Edit::Delete { removed } => {
                for (idx, sym) in removed.iter() {
                    let insert_at = (*idx).min(self.scene.symbols.len());
                    self.scene.symbols.insert(insert_at, sym.clone());
                }
            }
        }
    }

    fn after_history_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = DragState::None;
        self.sync_label_input(window, cx);
        cx.notify();
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_pending_rename(cx);
        let Some(edit) = self.undo_stack.pop() else {
            self.message = "没有可撤销的操作".to_owned();
            cx.notify();
            return;
        };
        self.revert_edit(&edit);
        self.redo_stack.push(edit);
        self.message = "已撤销".to_owned();
        self.after_history_change(window, cx);
    }

    fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_pending_rename(cx);
        let Some(edit) = self.redo_stack.pop() else {
            self.message = "没有可重做的操作".to_owned();
            cx.notify();
            return;
        };
        self.apply_edit(&edit);
        self.undo_stack.push(edit);
        self.message = "已重做".to_owned();
        self.after_history_change(window, cx);
    }

    // ----- viewport actions -------------------------------------------------

    fn fit_view(&mut self, cx: &mut Context<Self>) {
        trace("fit_view");
        self.sync_metrics();
        let bounds = self.scene.bounds();
        self.camera.fit(bounds, 56.0);
        cx.notify();
    }

    fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.camera.zoom = 1.0;
        cx.notify();
    }

    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        self.sync_metrics();
        let center = Vec2::new(self.camera.viewport_w * 0.5, self.camera.viewport_h * 0.5);
        self.camera.zoom_at(center, factor);
        cx.notify();
    }

    fn toggle_animation(&mut self, cx: &mut Context<Self>) {
        trace(format!("toggle_animation -> {}", !self.animating));
        self.animating = !self.animating;
        self.last_frame_at = None;
        self.anim_accum = 0.0;
        self.fps = 0.0;
        self.message = if self.animating {
            "仿真动画运行中（演示连线电平刷新）".to_owned()
        } else {
            "仿真动画已停止".to_owned()
        };
        cx.notify();
    }

    // ----- symbol actions ---------------------------------------------------

    fn add_symbol(&mut self, kind: SymbolKind, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_pending_rename(cx);
        self.sync_metrics();
        let center = self.camera.center;
        let n = self.add_serial;
        self.add_serial = n.wrapping_add(1);
        let jitter_x = ((n % 5) as f32 - 2.0) * 34.0;
        let jitter_y = (((n / 5) % 5) as f32) * 30.0;
        let pos = Vec2::new(
            (center.x - 36.0 + jitter_x).round(),
            (center.y - 24.0 + jitter_y).round(),
        );
        let uid = self.next_uid;
        self.next_uid += 1;
        for s in &mut self.scene.symbols {
            s.selected = false;
        }
        let sym = Symbol {
            kind,
            pos,
            name: format!("U{uid:04}"),
            state: Logic::Low,
            selected: true,
        };
        let edit = Edit::Add {
            symbols: vec![sym],
        };
        self.apply_edit(&edit);
        self.push_edit(edit);
        self.sync_label_input(window, cx);
        self.message = format!("已添加 {}（在右侧修改标签，Ctrl+Z 撤销）", kind.label());
        cx.notify();
    }

    fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_pending_rename(cx);
        let removed: Vec<(usize, Symbol)> = self
            .scene
            .symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| s.selected)
            .map(|(i, s)| (i, s.clone()))
            .collect();
        if removed.is_empty() {
            return;
        }
        let count = removed.len();
        let edit = Edit::Delete { removed };
        self.apply_edit(&edit);
        self.push_edit(edit);
        self.sync_label_input(window, cx);
        self.message = format!("已删除 {count} 个元件（Ctrl+Z 撤销）");
        cx.notify();
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_pending_rename(cx);
        for s in &mut self.scene.symbols {
            s.selected = true;
        }
        self.sync_label_input(window, cx);
        self.message = format!("已全选 {} 个元件", self.scene.symbols.len());
        cx.notify();
    }

    fn clear_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_pending_rename(cx);
        for s in &mut self.scene.symbols {
            s.selected = false;
        }
        self.sync_label_input(window, cx);
        cx.notify();
    }

    fn copy_selected_internal(&mut self, write_system: bool, cx: &mut Context<Self>) -> Vec<Symbol> {
        let selected: Vec<Symbol> = self
            .scene
            .symbols
            .iter()
            .filter(|s| s.selected)
            .cloned()
            .collect();
        if selected.is_empty() {
            return Vec::new();
        }
        self.clipboard = selected.clone();
        self.paste_serial = 0;
        if write_system {
            let mut text = String::from("DIGITAL-RS v1\n");
            for s in &selected {
                text.push_str(&format!(
                    "{}\t{:.2}\t{:.2}\t{}\n",
                    s.kind.label(),
                    s.pos.x,
                    s.pos.y,
                    s.name.replace(['\t', '\n'], " ")
                ));
            }
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        self.message = format!("已复制 {} 个元件到剪贴板", selected.len());
        cx.notify();
        selected
    }

    fn paste_items(&mut self, items: Vec<Symbol>, window: &mut Window, cx: &mut Context<Self>) {
        if items.is_empty() {
            return;
        }
        self.commit_pending_rename(cx);
        self.clipboard = items.clone();
        let offset = 36.0 * (self.paste_serial + 1) as f32;
        self.paste_serial = self.paste_serial.wrapping_add(1);
        for s in &mut self.scene.symbols {
            s.selected = false;
        }
        let pasted: Vec<Symbol> = items
            .into_iter()
            .map(|mut s| {
                s.pos = s.pos.add(Vec2::new(offset, offset));
                s.selected = true;
                s
            })
            .collect();
        let count = pasted.len();
        let edit = Edit::Add { symbols: pasted };
        self.apply_edit(&edit);
        self.push_edit(edit);
        self.sync_label_input(window, cx);
        self.message = format!("已粘贴 {count} 个元件");
        cx.notify();
    }

    fn paste_from_system(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let system_text = cx.read_from_clipboard().and_then(|item| item.text());
        let items = system_text
            .as_deref()
            .and_then(parse_symbols_text)
            .unwrap_or_else(|| self.clipboard.clone());
        if items.is_empty() {
            self.message = "剪贴板为空".to_owned();
            cx.notify();
            return;
        }
        self.paste_items(items, window, cx);
    }

    fn duplicate_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.copy_selected_internal(false, cx);
        if items.is_empty() {
            return;
        }
        self.paste_items(items, window, cx);
    }

    fn cut_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.copy_selected_internal(true, cx);
        if items.is_empty() {
            return;
        }
        self.delete_selected(window, cx);
        self.message = format!("已剪切 {} 个元件", self.clipboard.len());
        cx.notify();
    }

    fn nudge_selection(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        let indices = self.selected_indices();
        if indices.is_empty() {
            return;
        }
        self.commit_pending_rename(cx);
        let edit = Edit::Move {
            indices,
            delta: Vec2::new(dx, dy),
        };
        self.apply_edit(&edit);
        self.push_edit(edit);
        cx.notify();
    }

    // ----- native file dialog ----------------------------------------------

    fn open_dig(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // `rfd`'s async dialog runs the Win32 IFileDialog on its own COM
        // apartment thread, so the GPUI UI thread (and its borrow of `App`)
        // is never blocked by a nested modal message loop.
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("Digital circuit", &["dig"])
            .set_title("打开 .dig 文件")
            .set_parent(&*window);
        cx.spawn_in(window, async move |this, cx| {
            let Some(handle) = dialog.pick_file().await else {
                return;
            };
            let path = handle.path().to_path_buf();
            let _ = this.update_in(cx, |app, window, cx| app.finish_open_dig(path, window, cx));
        })
        .detach();
    }

    fn finish_open_dig(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = file_name(&path);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let (symbols, wires) = parse_dig(&text);
                if symbols.is_empty() && wires.is_empty() {
                    self.message = format!("{name}: 未识别到基础元件（spike 仅支持 AND/OR/XOR/NOT/DFF）");
                } else {
                    self.commit_pending_rename(cx);
                    self.scene = Scene { symbols, wires };
                    self.scene.apply_tick(0);
                    self.undo_stack.clear();
                    self.redo_stack.clear();
                    self.drag = DragState::None;
                    self.pending_rename = None;
                    self.next_uid = self.scene.symbols.len() as u32 + 1;
                    self.sync_metrics();
                    let bounds = self.scene.bounds();
                    self.camera.fit(bounds, 56.0);
                    self.sync_label_input(window, cx);
                    self.message = format!(
                        "已打开 {name}（{} 个元件 · {} 条连线）",
                        self.scene.symbols.len(),
                        self.scene.wires.len()
                    );
                }
            }
            Err(err) => {
                self.message = format!("读取 {name} 失败: {err}");
            }
        }
        cx.notify();
    }

    fn save_dig(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = rfd::AsyncFileDialog::new()
            .add_filter("Digital circuit", &["dig"])
            .set_file_name("circuit.dig")
            .set_title("保存为 .dig 文件")
            .set_parent(&*window);
        cx.spawn_in(window, async move |this, cx| {
            let Some(handle) = dialog.save_file().await else {
                return;
            };
            let path = handle.path().to_path_buf();
            let _ = this.update_in(cx, |app, _window, cx| {
                let name = file_name(&path);
                let xml = export_dig(&app.scene);
                match std::fs::write(&path, xml) {
                    Ok(()) => {
                        app.message = format!(
                            "已保存 {name}（{} 个元件 · {} 条连线）",
                            app.scene.symbols.len(),
                            app.scene.wires.len()
                        );
                    }
                    Err(err) => {
                        app.message = format!("写入 {name} 失败: {err}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ----- canvas mouse handlers -------------------------------------------

    fn on_canvas_left_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_metrics();
        window.focus(&self.canvas_focus, cx);
        let local = self.local_point(ev.position);

        trace(format!(
            "left_down pos=({:.1},{:.1}) local=({:.1},{:.1}) world=({:.1},{:.1}) zoom={:.3} center=({:.1},{:.1}) space={} shift={}",
            ev.position.x.as_f32(), ev.position.y.as_f32(), local.x, local.y,
            self.camera.screen_to_world(local).x, self.camera.screen_to_world(local).y,
            self.camera.zoom, self.camera.center.x, self.camera.center.y, self.space_down, ev.modifiers.shift
        ));

        if self.space_down {
            self.commit_pending_rename(cx);
            self.drag = DragState::Pan {
                last: local,
                button: MouseButton::Left,
            };
            cx.notify();
            return;
        }

        let world = self.camera.screen_to_world(local);
        trace(format!("hit_test -> {:?}", self.scene.hit_test(world)));
        if let Some(hit) = self.scene.hit_test(world) {
            if ev.modifiers.shift {
                self.commit_pending_rename(cx);
                self.scene.symbols[hit].selected = !self.scene.symbols[hit].selected;
                self.drag = DragState::None;
                self.sync_label_input(window, cx);
            } else {
                if !self.scene.symbols[hit].selected {
                    self.commit_pending_rename(cx);
                    for s in &mut self.scene.symbols {
                        s.selected = false;
                    }
                    self.scene.symbols[hit].selected = true;
                    self.sync_label_input(window, cx);
                }
                let indices = self.selected_indices();
                let starts: Vec<Vec2> = indices.iter().map(|&i| self.scene.symbols[i].pos).collect();
                self.drag = DragState::MoveSymbols {
                    last_world: world,
                    indices,
                    starts,
                    moved: false,
                };
            }
        } else {
            if !ev.modifiers.shift {
                self.commit_pending_rename(cx);
                for s in &mut self.scene.symbols {
                    s.selected = false;
                }
                self.sync_label_input(window, cx);
            }
            self.drag = DragState::Rubber {
                start: world,
                current: world,
                additive: ev.modifiers.shift,
            };
        }
        cx.notify();
    }

    fn on_canvas_pan_down(
        &mut self,
        ev: &MouseDownEvent,
        button: MouseButton,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_metrics();
        window.focus(&self.canvas_focus, cx);
        let local = self.local_point(ev.position);
        self.drag = DragState::Pan {
            last: local,
            button,
        };
        cx.notify();
    }

    fn on_canvas_mouse_move(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_metrics();
        let local = self.local_point(ev.position);
        let drag = std::mem::take(&mut self.drag);
        match drag {
            DragState::None => {}
            DragState::Pan { mut last, button } => {
                if ev.pressed_button == Some(button) {
                    let dx = local.x - last.x;
                    let dy = local.y - last.y;
                    last = local;
                    self.camera.pan_by_pixels(dx, dy);
                    self.drag = DragState::Pan { last, button };
                }
                cx.notify();
            }
            DragState::MoveSymbols {
                mut last_world,
                indices,
                starts,
                mut moved,
            } => {
                if ev.pressed_button == Some(MouseButton::Left) {
                    let world = self.camera.screen_to_world(local);
                    let dx = world.x - last_world.x;
                    let dy = world.y - last_world.y;
                    if dx != 0.0 || dy != 0.0 {
                        last_world = world;
                        moved = true;
                        for &i in &indices {
                            if let Some(s) = self.scene.symbols.get_mut(i) {
                                s.pos.x += dx;
                                s.pos.y += dy;
                            }
                        }
                    }
                    self.drag = DragState::MoveSymbols {
                        last_world,
                        indices,
                        starts,
                        moved,
                    };
                } else if moved {
                    // Button was released outside the canvas while we kept moving.
                    self.finish_move(indices, starts);
                }
                cx.notify();
            }
            DragState::Rubber {
                start,
                mut current,
                additive,
            } => {
                if ev.pressed_button == Some(MouseButton::Left) {
                    current = self.camera.screen_to_world(local);
                    self.drag = DragState::Rubber {
                        start,
                        current,
                        additive,
                    };
                } else {
                    self.finish_rubber(start, current, additive, window, cx);
                }
                cx.notify();
            }
        }
    }

    fn on_canvas_mouse_up(
        &mut self,
        ev: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_metrics();
        let button = ev.button;
        let drag = std::mem::take(&mut self.drag);
        match drag {
            DragState::Pan {
                button: pan_button, ..
            } if pan_button == button => {}
            DragState::MoveSymbols {
                indices,
                starts,
                moved,
                ..
            } if button == MouseButton::Left => {
                if moved {
                    self.finish_move(indices, starts);
                }
            }
            DragState::Rubber {
                start,
                current,
                additive,
            } if button == MouseButton::Left => {
                let current = if self.metrics.get().width > 1.0 {
                    self.camera.screen_to_world(self.local_point(ev.position))
                } else {
                    current
                };
                self.finish_rubber(start, current, additive, window, cx);
            }
            other => {
                // Not the button that owns the current drag: put it back.
                self.drag = other;
            }
        }
        cx.notify();
    }

    fn finish_move(&mut self, indices: Vec<usize>, starts: Vec<Vec2>) {
        if indices.is_empty() {
            return;
        }
        let first = indices[0];
        let delta = self.scene.symbols[first].pos.sub(starts[0]);
        if delta.x.abs() > 0.001 || delta.y.abs() > 0.001 {
            let count = indices.len();
            self.push_edit(Edit::Move { indices, delta });
            self.message = format!("已移动 {count} 个元件");
        }
    }

    fn finish_rubber(
        &mut self,
        start: Vec2,
        current: Vec2,
        additive: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rect = Rect::from_points(start, current);
        let min_size = 3.0 / self.camera.zoom.max(0.01);
        if rect.w < min_size && rect.h < min_size {
            return;
        }
        for s in &mut self.scene.symbols {
            let hit = s.bounds().intersects(&rect) || rect.contains(s.center());
            if additive {
                if hit {
                    s.selected = true;
                }
            } else {
                s.selected = hit;
            }
        }
        self.sync_label_input(window, cx);
    }

    fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        let drag = std::mem::take(&mut self.drag);
        if let DragState::MoveSymbols {
            indices, starts, ..
        } = drag
        {
            for (i, start) in indices.into_iter().zip(starts) {
                if let Some(s) = self.scene.symbols.get_mut(i) {
                    s.pos = start;
                }
            }
        }
        cx.notify();
    }

    fn on_canvas_scroll(&mut self, ev: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        trace(format!("scroll delta={:?} shift={}", ev.delta, ev.modifiers.shift));
        self.sync_metrics();
        let local = self.local_point(ev.position);
        let (dx, dy) = match ev.delta {
            ScrollDelta::Pixels(p) => (p.x.as_f32(), p.y.as_f32()),
            ScrollDelta::Lines(p) => (p.x * 40.0, p.y * 40.0),
        };
        if ev.modifiers.shift {
            let horiz = if dx.abs() > 0.01 { dx } else { dy };
            self.camera.pan_by_pixels(horiz, 0.0);
        } else {
            let factor = (dy * 0.0018).exp();
            self.camera.zoom_at(local, factor);
        }
        cx.notify();
    }

    fn on_canvas_pinch(&mut self, ev: &PinchEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.sync_metrics();
        let local = self.local_point(ev.position);
        let factor = (1.0 + ev.delta).clamp(0.5, 2.0);
        self.camera.zoom_at(local, factor);
        cx.notify();
    }

    // ----- keyboard handlers ------------------------------------------------

    fn on_canvas_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let modifiers = ks.modifiers;
        let ctrl = modifiers.control || modifiers.platform;
        trace(format!("canvas_key_down key={key:?} ctrl={ctrl} shift={} alt={}", modifiers.shift, modifiers.alt));

        if key == "space" && !ctrl {
            if !self.space_down {
                self.space_down = true;
                cx.notify();
            }
            return;
        }

        if ctrl {
            match key {
                "a" => self.select_all(window, cx),
                "c" => {
                    self.copy_selected_internal(true, cx);
                }
                "x" => self.cut_selected(window, cx),
                "v" => self.paste_from_system(window, cx),
                "d" => self.duplicate_selected(window, cx),
                // Undo/redo are handled globally on the root element so they
                // also work while the inspector text input is focused.
                _ => {}
            }
            return;
        }

        match key {
            "escape" => {
                if matches!(&self.drag, DragState::None) {
                    self.clear_selection(window, cx);
                } else {
                    self.cancel_drag(cx);
                }
            }
            "delete" | "backspace" => self.delete_selected(window, cx),
            "f" | "home" => self.fit_view(cx),
            "0" => self.reset_zoom(cx),
            "=" | "+" | "add" | "num_add" => self.zoom_by(1.25, cx),
            "-" | "_" | "subtract" | "num_subtract" => self.zoom_by(0.8, cx),
            "up" => self.arrow_action(0.0, -1.0, cx),
            "down" => self.arrow_action(0.0, 1.0, cx),
            "left" => self.arrow_action(-1.0, 0.0, cx),
            "right" => self.arrow_action(1.0, 0.0, cx),
            _ => {}
        }
    }

    fn on_canvas_key_up(
        &mut self,
        ev: &KeyUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ev.keystroke.key == "space" && self.space_down {
            self.space_down = false;
            cx.notify();
        }
    }

    fn on_root_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        let modifiers = ks.modifiers;
        let ctrl = modifiers.control || modifiers.platform;
        trace(format!("root_key_down key={key:?} ctrl={ctrl} shift={}", modifiers.shift));

        if key == "escape" {
            let input_focused = self.label_input.read(cx).is_focused(window);
            if input_focused && matches!(&self.drag, DragState::None) {
                self.commit_pending_rename(cx);
                window.focus(&self.canvas_focus, cx);
                cx.notify();
            }
            return;
        }
        if ctrl && key == "z" {
            if modifiers.shift {
                self.redo(window, cx);
            } else {
                self.undo(window, cx);
            }
        } else if ctrl && key == "y" {
            self.redo(window, cx);
        }
    }

    fn arrow_action(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        if self.scene.selected_count() > 0 {
            self.nudge_selection(dx * 10.0, dy * 10.0, cx);
        } else {
            self.sync_metrics();
            self.camera.pan_by_pixels(-dx * 90.0, -dy * 90.0);
            cx.notify();
        }
    }

    // ----- animation --------------------------------------------------------

    fn advance_animation(&mut self, window: &mut Window) {
        if !self.animating {
            return;
        }
        let now = Instant::now();
        if let Some(prev) = self.last_frame_at {
            let dt = now.duration_since(prev).as_secs_f32().min(0.25);
            if dt > 0.0005 {
                let inst = 1.0 / dt;
                self.fps = if self.fps <= 1.0 {
                    inst
                } else {
                    self.fps * 0.9 + inst * 0.1
                };
            }
            self.anim_accum += dt;
            let mut steps = 0;
            while self.anim_accum >= 0.15 && steps < 4 {
                self.anim_accum -= 0.15;
                self.tick = self.tick.wrapping_add(1);
                self.scene.apply_tick(self.tick);
                steps += 1;
            }
        }
        self.last_frame_at = Some(now);
        window.request_animation_frame();
    }

    // ----- toolbar ----------------------------------------------------------

    fn render_toolbar(&self, cx: &mut Context<Self>) -> Div {
        let mut buttons: Vec<AnyElement> = Vec::new();

        buttons.push(
            toolbar_button(
                "btn-open",
                "打开 .dig",
                true,
                false,
                cx.listener(|this, _: &ClickEvent, window, cx| this.open_dig(window, cx)),
            )
            .into_any_element(),
        );
        buttons.push(
            toolbar_button(
                "btn-save",
                "保存 .dig",
                true,
                false,
                cx.listener(|this, _: &ClickEvent, window, cx| this.save_dig(window, cx)),
            )
            .into_any_element(),
        );
        buttons.push(v_divider().into_any_element());
        buttons.push(
            toolbar_button(
                "btn-undo",
                "↶ 撤销",
                !self.undo_stack.is_empty(),
                false,
                cx.listener(|this, _: &ClickEvent, window, cx| this.undo(window, cx)),
            )
            .into_any_element(),
        );
        buttons.push(
            toolbar_button(
                "btn-redo",
                "↷ 重做",
                !self.redo_stack.is_empty(),
                false,
                cx.listener(|this, _: &ClickEvent, window, cx| this.redo(window, cx)),
            )
            .into_any_element(),
        );
        buttons.push(v_divider().into_any_element());

        // Zoom cluster
        buttons.push(
            toolbar_button(
                "btn-zoom-out",
                "−",
                true,
                false,
                cx.listener(|this, _: &ClickEvent, _window, cx| this.zoom_by(0.8, cx)),
            )
            .into_any_element(),
        );
        buttons.push(
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(px(62.))
                .h(px(30.))
                .rounded_md()
                .bg(c(0x0B1119FF))
                .border_1()
                .border_color(c(0x1B2838FF))
                .font_family(FONT_MONO)
                .text_size(px(12.5))
                .text_color(c(0x9FE8FAFF))
                .child(format!("{:.0}%", self.camera.zoom * 100.0))
                .into_any_element(),
        );
        buttons.push(
            toolbar_button(
                "btn-zoom-in",
                "+",
                true,
                false,
                cx.listener(|this, _: &ClickEvent, _window, cx| this.zoom_by(1.25, cx)),
            )
            .into_any_element(),
        );
        buttons.push(
            toolbar_button(
                "btn-fit",
                "适配 F",
                true,
                false,
                cx.listener(|this, _: &ClickEvent, _window, cx| this.fit_view(cx)),
            )
            .into_any_element(),
        );
        buttons.push(v_divider().into_any_element());

        let run_label = if self.animating { "■ 停止" } else { "▶ 运行" };
        buttons.push(
            toolbar_button(
                "btn-run",
                run_label,
                true,
                true,
                cx.listener(|this, _: &ClickEvent, _window, cx| this.toggle_animation(cx)),
            )
            .into_any_element(),
        );

        div()
            .flex()
            .items_center()
            .gap_2()
            .h(px(54.))
            .px_4()
            .flex_shrink_0()
            .w_full()
            .bg(c(0x0E141CFF))
            .border_b_1()
            .border_color(c(0x1A2534FF))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .rounded_lg()
                    .bg(c(0x0E3A44FF))
                    .border_1()
                    .border_color(c(0x1D6B78FF))
                    .text_color(c(0x5EEAD4FF))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(17.))
                    .child("D"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .ml_1()
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(0xEAF2FBFF))
                            .line_height(px(19.))
                            .child("Digital-RS"),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(c(0x7489A3FF))
                            .line_height(px(13.))
                            .child("GPUI 0.3 · Canvas Spike"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .ml_2()
                    .px_2()
                    .py_1()
                    .rounded_full()
                    .bg(c(0x101B28FF))
                    .border_1()
                    .border_color(c(0x1E2D41FF))
                    .text_xs()
                    .text_color(c(0x8FA1B8FF))
                    .child(dot(6.0, 0x2DD4BFFF))
                    .child(format!(
                        "{} 符号 · {} 连线",
                        fmt_usize(self.scene.symbols.len()),
                        fmt_usize(self.scene.wires.len())
                    )),
            )
            .child(div().flex_1())
            .children(buttons)
    }

    // ----- left panel -------------------------------------------------------

    fn render_left(&self, cx: &mut Context<Self>) -> Div {
        let mut children: Vec<AnyElement> = Vec::new();
        children.push(panel_header("元件库", "LIBRARY", "点击添加").into_any_element());

        for entry in LIBRARY {
            let kind = entry.kind;
            let row = div()
                .id(SharedString::from(format!("lib-{}", entry.en)))
                .flex()
                .items_center()
                .gap_3()
                .mx_3()
                .mb_1()
                .px_2()
                .py_2()
                .rounded_lg()
                .cursor_pointer()
                .hover(|s| s.bg(c(0x162131FF)))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.add_symbol(kind, window, cx)
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(34.))
                        .rounded_md()
                        .bg(c(entry.bg))
                        .border_1()
                        .border_color(c(entry.border))
                        .text_color(c(entry.fg))
                        .font_family(FONT_MONO)
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(entry.glyph),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .child(
                            div()
                                .text_sm()
                                .text_color(c(0xD9E4F2FF))
                                .line_height(px(18.))
                                .child(entry.en),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(0x7387A1FF))
                                .line_height(px(15.))
                                .child(entry.zh),
                        ),
                )
                .child(
                    div()
                        .text_size(px(15.))
                        .text_color(c(0x44566EFF))
                        .child("＋"),
                );
            children.push(row.into_any_element());
        }

        children.push(divider_h().into_any_element());
        children.push(panel_header("基准场景", "BENCHMARK", "").into_any_element());

        children.push(
            div()
                .flex()
                .gap_2()
                .px_3()
                .mb_2()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(c(0x101A26FF))
                        .border_1()
                        .border_color(c(0x1C2A3BFF))
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(18.))
                                .text_color(c(0x5EEAD4FF))
                                .line_height(px(22.))
                                .child(fmt_usize(self.scene.symbols.len())),
                        )
                        .child(div().text_xs().text_color(c(0x7387A1FF)).child("逻辑符号")),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .px_3()
                        .py_2()
                        .rounded_lg()
                        .bg(c(0x101A26FF))
                        .border_1()
                        .border_color(c(0x1C2A3BFF))
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(18.))
                                .text_color(c(0x7DD3FCFF))
                                .line_height(px(22.))
                                .child(fmt_usize(self.scene.wires.len())),
                        )
                        .child(div().text_xs().text_color(c(0x7387A1FF)).child("正交连线")),
                )
                .into_any_element(),
        );

        children.push(
            div()
                .mx_3()
                .mb_3()
                .px_3()
                .py_2()
                .rounded_lg()
                .bg(c(0x0E1824FF))
                .border_1()
                .border_color(c(0x1A2A3CFF))
                .text_xs()
                .text_color(c(0x7E93ADFF))
                .line_height(px(17.))
                .child("确定性种子生成 · 视口剔除 · 低缩放时切换 LOD 简化图元，放大后恢复矢量门电路与标签。")
                .into_any_element(),
        );

        children.push(divider_h().into_any_element());
        children.push(
            div()
                .mx_3()
                .mt_3()
                .px_3()
                .py_3()
                .rounded_lg()
                .bg(c(0x0F1D27FF))
                .border_1()
                .border_color(c(0x1D3D4AFF))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(0x67E8F9FF))
                        .mb_1()
                        .child("中文输入法测试"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(0x8BA2BCFF))
                        .line_height(px(17.))
                        .child("选中任意元件，在右侧「标签」输入框中用中文输入法改名，画布会实时更新。"),
                )
                .into_any_element(),
        );

        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(238.))
            .h_full()
            .overflow_hidden()
            .bg(c(0x0D131BFF))
            .border_r_1()
            .border_color(c(0x1A2534FF))
            .child(
                // Scrollable so the panel degrades gracefully on short windows
                // instead of being clipped by the status bar.
                div()
                    .id("left-panel-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .pb_3()
                    .children(children),
            )
    }

    // ----- center canvas ----------------------------------------------------

    fn render_canvas(&self, cx: &mut Context<Self>) -> Div {
        let entity = cx.entity();
        let metrics = self.metrics.clone();
        let frame_info = self.frame_info.clone();
        let announced = self.announced.clone();
        let animating = self.animating;

        let prepaint = {
            let entity = entity.clone();
            let metrics = metrics.clone();
            let frame_info = frame_info.clone();
            let announced = announced.clone();
            move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| -> DrawList {
                let w = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32();
                metrics.set(CanvasMetrics {
                    origin_x: bounds.origin.x.as_f32(),
                    origin_y: bounds.origin.y.as_f32(),
                    width: w,
                    height: h,
                });

                let t0 = Instant::now();
                let (dl, stats) = {
                    let this = entity.read(cx);
                    let mut cam = this.camera;
                    cam.viewport_w = w;
                    cam.viewport_h = h;
                    let dl = scene::build_draw_list(&this.scene, &cam, this.rubber_world());
                    let stats = dl.stats;
                    (dl, stats)
                };
                let build_ms = t0.elapsed().as_secs_f32() * 1000.0;

                let mut info = frame_info.get();
                info.visible_symbols = stats.visible_symbols;
                info.visible_wires = stats.visible_wires;
                info.visible_labels = stats.visible_labels;
                info.simplified = stats.simplified_symbols;
                info.primitives = dl.primitive_count();
                info.build_ms = build_ms;
                frame_info.set(info);

                // The status bar reads `frame_info` during render, which runs
                // before prepaint. Refresh once more when the numbers moved.
                let key = StatsKey {
                    visible_symbols: stats.visible_symbols,
                    visible_wires: stats.visible_wires,
                    visible_labels: stats.visible_labels,
                    simplified: stats.simplified_symbols,
                };
                if announced.get() != key {
                    announced.set(key);
                    if !animating {
                        let entity = entity.clone();
                        window.on_next_frame(move |_window, cx| {
                            entity.update(cx, |_, cx| cx.notify());
                        });
                    }
                }
                dl
            }
        };

        let paint = {
            let frame_info = frame_info.clone();
            move |bounds: Bounds<Pixels>,
                  dl: DrawList,
                  window: &mut Window,
                  cx: &mut App| {
                let t0 = Instant::now();
                // The draw list is in canvas-local coordinates; GPUI paints in
                // window coordinates, so every primitive is offset by the
                // canvas origin recorded in `bounds`.
                let offset = Vec2::new(bounds.origin.x.as_f32(), bounds.origin.y.as_f32());
                paint_draw_list(&dl, offset, window, cx);
                let paint_ms = t0.elapsed().as_secs_f32() * 1000.0;
                let mut info = frame_info.get();
                info.paint_ms = paint_ms;
                frame_info.set(info);
            }
        };

        let cursor = if matches!(&self.drag, DragState::Pan { .. }) {
            CursorStyle::ClosedHand
        } else if self.space_down {
            CursorStyle::OpenHand
        } else {
            CursorStyle::Arrow
        };

        let info = self.frame_info.get();
        let lod_label = if info.simplified {
            "LOD 简化图元（放大恢复矢量）"
        } else {
            "LOD 精细矢量"
        };
        let lod_color = if info.simplified {
            0xFBBF24FF
        } else {
            0x2DD4BFFF
        };

        div()
            .relative()
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .overflow_hidden()
            .bg(c(0x0B0F14FF))
            .child(canvas(prepaint, paint).absolute().top_0().left_0().size_full())
            .child(
                div()
                    .absolute()
                    .top(px(12.))
                    .left(px(12.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(c(0x0C141EE6))
                    .border_1()
                    .border_color(c(0x1F2E42FF))
                    .text_xs()
                    .text_color(c(0x9DB2CBFF))
                    .child(dot(6.0, lod_color))
                    .child(lod_label)
                    .child(div().text_color(c(0x3E5068FF)).child("│"))
                    .child(format!(
                        "视口 {} 符号 / {} 连线",
                        fmt_usize(info.visible_symbols),
                        fmt_usize(info.visible_wires)
                    ))
                    .child(div().text_color(c(0x3E5068FF)).child("│"))
                    .child(format!("标签 {}", fmt_usize(info.visible_labels))),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(12.))
                    .left(px(12.))
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .bg(c(0x0C141EB3))
                    .border_1()
                    .border_color(c(0x1A2738FF))
                    .text_xs()
                    .text_color(c(0x6F84A0FF))
                    .child("左键 选择/拖动 · 中键/右键/空格+左键 平移 · 滚轮 光标缩放 · F 适配"),
            )
            .child(
                div()
                    .id("canvas")
                    .track_focus(&self.canvas_focus)
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .cursor(cursor)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(Self::on_canvas_left_down),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                            this.on_canvas_pan_down(ev, MouseButton::Middle, window, cx)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                            this.on_canvas_pan_down(ev, MouseButton::Right, window, cx)
                        }),
                    )
                    .on_mouse_move(cx.listener(Self::on_canvas_mouse_move))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::on_canvas_mouse_up))
                    .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_canvas_mouse_up))
                    .on_mouse_up(MouseButton::Right, cx.listener(Self::on_canvas_mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_canvas_mouse_up))
                    .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::on_canvas_mouse_up))
                    .on_mouse_up_out(MouseButton::Right, cx.listener(Self::on_canvas_mouse_up))
                    .on_scroll(cx.listener(Self::on_canvas_scroll))
                    .on_pinch(cx.listener(Self::on_canvas_pinch))
                    .on_key_down(cx.listener(Self::on_canvas_key_down))
                    .on_key_up(cx.listener(Self::on_canvas_key_up)),
            )
    }

    // ----- right panel ------------------------------------------------------

    fn render_right(&self, cx: &mut Context<Self>) -> Div {
        let selected = self.scene.selected_count();
        let mut children: Vec<AnyElement> = Vec::new();

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px_4()
            .pt_4()
            .pb_2()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(0x7C90AAFF))
                    .child("属性  INSPECTOR"),
            )
            .child(
                div()
                    .px_2()
                    .py(px(2.))
                    .rounded_full()
                    .bg(if selected > 0 {
                        c(0x123244FF)
                    } else {
                        c(0x121C29FF)
                    })
                    .text_xs()
                    .text_color(if selected > 0 {
                        c(0x7DD3FCFF)
                    } else {
                        c(0x5E7189FF)
                    })
                    .child(format!("已选 {selected}")),
            );
        children.push(header.into_any_element());

        match selected {
            0 => {
                children.push(
                    div()
                        .mx_3()
                        .mt_1()
                        .px_3()
                        .py_3()
                        .rounded_lg()
                        .bg(c(0x101A26FF))
                        .border_1()
                        .border_color(c(0x1C2A3BFF))
                        .child(
                            div()
                                .text_sm()
                                .text_color(c(0xD5E1F2FF))
                                .mb_1()
                                .child("未选择元件"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(0x8296B0FF))
                                .line_height(px(18.))
                                .child("单击画布中的元件进行选择；在空白处拖动可框选多个元件。"),
                        )
                        .into_any_element(),
                );
            }
            1 => {
                if let Some(idx) = self.scene.single_selected() {
                    let sym = &self.scene.symbols[idx];
                    let kind_en = kind_en(sym.kind);
                    let kind_zh = kind_zh(sym.kind);
                    let state_color = sym.state.color();
                    let card = div()
                        .mx_3()
                        .mt_1()
                        .px_3()
                        .py_3()
                        .rounded_lg()
                        .bg(c(0x101A26FF))
                        .border_1()
                        .border_color(c(0x1C2A3BFF))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .pb_3()
                                .border_b_1()
                                .border_color(c(0x19263AFF))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .size(px(42.))
                                        .rounded_lg()
                                        .bg(c(0x12283AFF))
                                        .border_1()
                                        .border_color(c(0x1F4A63FF))
                                        .font_family(FONT_MONO)
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(0x7DD3FCFF))
                                        .child(kind_glyph(sym.kind)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .flex_1()
                                        .child(
                                            div()
                                                .text_size(px(16.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(0xEAF2FBFF))
                                                .line_height(px(21.))
                                                .child(format!("{kind_en} · {kind_zh}")),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(c(0x7387A1FF))
                                                .child(format!("#{idx} · 符号索引")),
                                        ),
                                ),
                        )
                        .child(kv_row("位置 X", format!("{:.1}", sym.pos.x), true))
                        .child(kv_row("位置 Y", format!("{:.1}", sym.pos.y), true))
                        .child(kv_row("名称", sym.name.clone(), false))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(12.))
                                .py(px(7.))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(c(0x7C90AAFF))
                                        .child("引脚"),
                                )
                                .child(
                                    div()
                                        .font_family(FONT_MONO)
                                        .text_size(px(12.))
                                        .text_color(c(0xCBD8E8FF))
                                        .child(format!(
                                            "{} 入 / 1 出",
                                            sym.kind.input_count()
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(12.))
                                .py(px(7.))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(c(0x7C90AAFF))
                                        .child("仿真状态"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(dot(8.0, state_color))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(c(state_color))
                                                .child(logic_label(sym.state)),
                                        ),
                                ),
                        );
                    children.push(card.into_any_element());

                    // Label editor (IME capable)
                    let label_child: AnyElement = self.label_input.clone().into_any_element();
                    children.push(
                        div()
                            .mx_3()
                            .mt_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .mb_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(0x7C90AAFF))
                                            .child("标签  LABEL"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(c(0x4F637CFF))
                                            .child("实时同步画布"),
                                    ),
                            )
                            .child(label_child)
                            .child(
                                div()
                                    .mt_1()
                                    .text_xs()
                                    .text_color(c(0x62768FFF))
                                    .line_height(px(16.))
                                    .child("支持中文输入法（IME）组词与系统剪贴板粘贴"),
                            )
                            .into_any_element(),
                    );

                    children.push(
                        div()
                            .flex()
                            .gap_2()
                            .mx_3()
                            .mt_3()
                            .child(
                                toolbar_button(
                                    "btn-dup",
                                    "复制一份",
                                    true,
                                    false,
                                    cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.duplicate_selected(window, cx)
                                    }),
                                )
                                .flex_1()
                                .into_any_element(),
                            )
                            .child(
                                toolbar_button(
                                    "btn-del",
                                    "删除",
                                    true,
                                    false,
                                    cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.delete_selected(window, cx)
                                    }),
                                )
                                .flex_1()
                                .into_any_element(),
                            )
                            .into_any_element(),
                    );
                }
            }
            n => {
                let info = div()
                    .mx_3()
                    .mt_1()
                    .px_3()
                    .py_3()
                    .rounded_lg()
                    .bg(c(0x101A26FF))
                    .border_1()
                    .border_color(c(0x1C2A3BFF))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_family(FONT_MONO)
                            .text_color(c(0x7DD3FCFF))
                            .line_height(px(26.))
                            .child(format!("{n} 个元件")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(0x8296B0FF))
                            .line_height(px(18.))
                            .mt_1()
                            .child("拖动任意已选元件可整体移动；方向键每次微调 10 个单位。"),
                    );
                children.push(info.into_any_element());
                children.push(
                    div()
                        .flex()
                        .gap_2()
                        .mx_3()
                        .mt_3()
                        .child(
                            toolbar_button(
                                "btn-copy-multi",
                                "复制 Ctrl+C",
                                true,
                                false,
                                cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    this.copy_selected_internal(true, cx);
                                }),
                            )
                            .flex_1()
                            .into_any_element(),
                        )
                        .child(
                            toolbar_button(
                                "btn-del-multi",
                                "删除 Del",
                                true,
                                false,
                                cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.delete_selected(window, cx)
                                }),
                            )
                            .flex_1()
                            .into_any_element(),
                        )
                        .into_any_element(),
                );
            }
        }

        // Static shortcut reference
        children.push(divider_h().into_any_element());
        children.push(
            div()
                .px_4()
                .pt_2()
                .pb_1()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(0x7C90AAFF))
                .child("快捷键  SHORTCUTS")
                .into_any_element(),
        );
        children.push(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .px_3()
                .pb_3()
                .children(
                    [
                        ("Ctrl+Z / Ctrl+Y", "撤销 / 重做"),
                        ("Ctrl+C / V / X", "复制 / 粘贴 / 剪切"),
                        ("Ctrl+D / Delete", "复制一份 / 删除所选"),
                        ("Ctrl+A / Esc", "全选 / 取消选择"),
                        ("F / 0 / + / -", "适配视图 / 100% / 缩放"),
                        ("空格 + 左键", "平移画布"),
                    ]
                    .into_iter()
                    .map(|(keys, desc)| {
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .px_2()
                                    .py(px(2.))
                                    .rounded_md()
                                    .bg(c(0x121C29FF))
                                    .border_1()
                                    .border_color(c(0x1C2A3BFF))
                                    .font_family(FONT_MONO)
                                    .text_size(px(10.5))
                                    .text_color(c(0xA9BCD3FF))
                                    .child(keys),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(0x7387A1FF))
                                    .child(desc),
                            )
                            .into_any_element()
                    }),
                )
                .into_any_element(),
        );

        div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(304.))
            .h_full()
            .overflow_hidden()
            .bg(c(0x0D131BFF))
            .border_l_1()
            .border_color(c(0x1A2534FF))
            .child(
                div()
                    .id("right-panel-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .pb_3()
                    .children(children),
            )
    }

    // ----- status bar -------------------------------------------------------

    fn render_status(&self) -> Div {
        let info = self.frame_info.get();
        let lod = if info.simplified {
            "LOD 简化"
        } else {
            "LOD 精细"
        };

        let mut children: Vec<AnyElement> = Vec::new();
        children.push(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(dot(6.0, 0x2DD4BFFF))
                .child(format!(
                    "{} 符号 · {} 连线",
                    fmt_usize(self.scene.symbols.len()),
                    fmt_usize(self.scene.wires.len())
                ))
                .into_any_element(),
        );
        children.push(
            div()
                .text_color(c(0x3E5068FF))
                .child("│")
                .into_any_element(),
        );
        children.push(
            div()
                .child(format!(
                    "视口 {} / {} · 标签 {} · {lod}",
                    fmt_usize(info.visible_symbols),
                    fmt_usize(info.visible_wires),
                    fmt_usize(info.visible_labels)
                ))
                .into_any_element(),
        );
        if !self.message.is_empty() {
            children.push(
                div()
                    .text_color(c(0x3E5068FF))
                    .child("│")
                    .into_any_element(),
            );
            children.push(
                div()
                    .text_color(c(0x67E8F9FF))
                    .child(self.message.clone())
                    .into_any_element(),
            );
        }
        children.push(div().flex_1().into_any_element());
        children.push(
            div()
                .font_family(FONT_MONO)
                .text_size(px(11.))
                .text_color(c(0x8296B0FF))
                .child(format!(
                    "构建 {:.2} ms · 绘制 {:.2} ms · 图元 {}",
                    info.build_ms,
                    info.paint_ms,
                    fmt_usize(info.primitives)
                ))
                .into_any_element(),
        );
        children.push(
            div()
                .text_color(c(0x3E5068FF))
                .child("│")
                .into_any_element(),
        );
        if self.animating {
            children.push(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_color(c(0x5EEAD4FF))
                    .child(dot(6.0, 0x2DD4BFFF))
                    .child(format!("动画 {:.1} FPS", self.fps))
                    .into_any_element(),
            );
        } else {
            children.push(
                div()
                    .text_color(c(0x62768FFF))
                    .child("空闲（按 ▶ 运行 测试动画帧率）")
                    .into_any_element(),
            );
        }
        children.push(
            div()
                .text_color(c(0x3E5068FF))
                .child("│")
                .into_any_element(),
        );
        children.push(
            div()
                .font_family(FONT_MONO)
                .text_size(px(11.))
                .text_color(c(0x9FE8FAFF))
                .child(format!("缩放 {:.0}%", self.camera.zoom * 100.0))
                .into_any_element(),
        );

        div()
            .flex()
            .items_center()
            .gap_3()
            .h(px(30.))
            .px_4()
            .w_full()
            .flex_shrink_0()
            .bg(c(0x0C121AFF))
            .border_t_1()
            .border_color(c(0x18222FFF))
            .text_xs()
            .text_color(c(0x8296B0FF))
            .children(children)
    }
}

impl Render for DigitalApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.advance_animation(window);

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(c(0x0B0F14FF))
            .text_color(c(0xE2E8F0FF))
            .text_sm()
            .font_family(FONT_UI)
            .on_key_down(cx.listener(Self::on_root_key_down))
            .child(self.render_toolbar(cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .child(self.render_left(cx))
                    .child(self.render_canvas(cx))
                    .child(self.render_right(cx)),
            )
            .child(self.render_status())
    }
}

// ---------------------------------------------------------------------------
// Painting the draw list
// ---------------------------------------------------------------------------

fn paint_draw_list(dl: &DrawList, offset: Vec2, window: &mut Window, cx: &mut App) {
    // Grid
    paint_batched_stroke(
        &dl.grid_minor.points,
        &dl.grid_minor.subpaths,
        dl.grid_minor.width,
        dl.grid_minor.color,
        offset,
        window,
    );
    paint_batched_stroke(
        &dl.grid_major.points,
        &dl.grid_major.subpaths,
        dl.grid_major.width,
        dl.grid_major.color,
        offset,
        window,
    );

    // Wires (one stroked path per logic state)
    for batch in &dl.wire_batches {
        paint_batched_stroke(
            &batch.points,
            &batch.subpaths,
            batch.width,
            batch.color,
            offset,
            window,
        );
    }

    // Filled symbol bodies
    for cmd in &dl.symbol_fills {
        let pts = path_points(&dl.points, cmd.start, cmd.len);
        if pts.len() >= 3 {
            let mut pb = PathBuilder::fill();
            pb.move_to(point(px(pts[0].x), px(pts[0].y)));
            for p in &pts[1..] {
                pb.line_to(point(px(p.x), px(p.y)));
            }
            pb.close();
            pb.translate(point(px(offset.x), px(offset.y)));
            if let Ok(path) = pb.build() {
                window.paint_path(path, rgba(cmd.color));
            }
        }
    }

    // Symbol outlines, pins and glyph strokes
    for cmd in &dl.symbol_strokes {
        let pts = path_points(&dl.points, cmd.start, cmd.len);
        if pts.len() < 2 {
            continue;
        }
        let mut pb = PathBuilder::stroke(px(cmd.width)).with_style(PathStyle::Stroke(
            StrokeOptions {
                line_width: cmd.width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                miter_limit: 4.0,
            },
        ));
        pb.move_to(point(px(pts[0].x), px(pts[0].y)));
        for p in &pts[1..] {
            pb.line_to(point(px(p.x), px(p.y)));
        }
        if cmd.closed {
            pb.close();
        }
        pb.translate(point(px(offset.x), px(offset.y)));
        if let Ok(path) = pb.build() {
            window.paint_path(path, rgba(cmd.color));
        }
    }

    // Simplified symbols + state dots
    for q in &dl.symbol_quads {
        paint_quad_cmd(q, offset, window);
    }

    // Labels
    for text in &dl.texts {
        paint_text_cmd(text, offset, window, cx);
    }

    // Overlays (selection rubber band)
    for q in &dl.overlay_quads {
        paint_quad_cmd(q, offset, window);
    }
}

fn path_points(points: &[Vec2], start: u32, len: u32) -> &[Vec2] {
    let start = start as usize;
    let end = (start + len as usize).min(points.len());
    if start >= end {
        &[]
    } else {
        &points[start..end]
    }
}

fn paint_batched_stroke(
    points: &[Vec2],
    subpaths: &[(u32, u32)],
    width: f32,
    color: u32,
    offset: Vec2,
    window: &mut Window,
) {
    if subpaths.is_empty() {
        return;
    }
    let mut pb = PathBuilder::stroke(px(width));
    let mut any = false;
    for &(start, len) in subpaths {
        let pts = path_points(points, start, len);
        if pts.len() < 2 {
            continue;
        }
        any = true;
        pb.move_to(point(px(pts[0].x), px(pts[0].y)));
        for p in &pts[1..] {
            pb.line_to(point(px(p.x), px(p.y)));
        }
    }
    if !any {
        return;
    }
    pb.translate(point(px(offset.x), px(offset.y)));
    if let Ok(path) = pb.build() {
        window.paint_path(path, rgba(color));
    }
}

fn paint_quad_cmd(q: &scene::QuadCmd, offset: Vec2, window: &mut Window) {
    if q.w <= 0.0 || q.h <= 0.0 {
        return;
    }
    let bounds = Bounds::new(
        point(px(q.x + offset.x), px(q.y + offset.y)),
        size(px(q.w), px(q.h)),
    );
    window.paint_quad(quad(
        bounds,
        px(q.radius.max(0.0)),
        rgba(q.color),
        px(q.border_w.max(0.0)),
        rgba(q.border_color),
        BorderStyle::Solid,
    ));
}

fn paint_text_cmd(t: &scene::TextCmd, offset: Vec2, window: &mut Window, cx: &mut App) {
    if t.text.is_empty() {
        return;
    }
    let mut f = font(FONT_UI);
    if t.bold {
        f = f.bold();
    }
    let run = TextRun {
        len: t.text.len(),
        font: f,
        color: rgba(t.color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(SharedString::from(t.text.clone()), px(t.size), &[run], None);
    let width = line.width().as_f32();
    let x = if t.centered { t.x - width * 0.5 } else { t.x };
    let line_height = px(t.size * 1.25);
    let _ = line.paint(
        point(px(offset.x + x), px(offset.y + t.y)),
        line_height,
        TextAlign::Left,
        None,
        window,
        cx,
    );
}

// ---------------------------------------------------------------------------
// Small UI building blocks
// ---------------------------------------------------------------------------

fn c(hex: u32) -> gpui::Rgba {
    rgba(hex)
}

fn dot(size_px: f32, color: u32) -> Div {
    div()
        .flex_shrink_0()
        .size(px(size_px))
        .rounded_full()
        .bg(c(color))
}

fn v_divider() -> Div {
    div().w(px(1.)).h(px(22.)).mx_1().bg(c(0x1E2A3AFF))
}

fn divider_h() -> Div {
    div().h(px(1.)).w_full().my_3().bg(c(0x18222FFF))
}

fn panel_header(zh: &str, en: &str, hint: &str) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px_4()
        .pt_4()
        .pb_2()
        .child(
            div()
                .flex()
                .items_baseline()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(0xD5E1F2FF))
                        .child(zh.to_owned()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(0x5A6E88FF))
                        .child(en.to_owned()),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(c(0x4F637CFF))
                .child(hint.to_owned()),
        )
}

fn toolbar_button(
    id: &'static str,
    label: impl Into<SharedString>,
    enabled: bool,
    accent: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (bg, hover_bg, border, fg) = if accent {
        (0x0E3A44FF, 0x134956FF, 0x1D6B78FF, 0x99F6E4FF)
    } else if enabled {
        (0x142031FF, 0x1C2C42FF, 0x22344AFF, 0xD5E1F2FF)
    } else {
        (0x101925FF, 0x101925FF, 0x1A2738FF, 0x4D5F76FF)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(30.))
        .px_3()
        .rounded_md()
        .flex_shrink_0()
        .border_1()
        .border_color(c(border))
        .bg(c(bg))
        .text_color(c(fg))
        .text_size(px(12.5))
        .cursor_pointer()
        .hover(move |s| s.bg(c(hover_bg)))
        .on_click(on_click)
        .child(label.into())
}

fn kv_row(label: &'static str, value: impl Into<SharedString>, mono: bool) -> Div {
    let mut value_div = div()
        .text_color(c(0xD5E1F2FF))
        .text_size(px(12.5))
        .child(value.into());
    if mono {
        value_div = value_div.font_family(FONT_MONO).text_size(px(12.));
    }
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(12.))
        .py(px(7.))
        .border_b_1()
        .border_color(c(0x16202EFF))
        .child(
            div()
                .text_xs()
                .text_color(c(0x7C90AAFF))
                .child(label),
        )
        .child(value_div)
}

struct LibEntry {
    kind: SymbolKind,
    en: &'static str,
    zh: &'static str,
    glyph: &'static str,
    bg: u32,
    border: u32,
    fg: u32,
}

const LIBRARY: [LibEntry; 5] = [
    LibEntry {
        kind: SymbolKind::And,
        en: "AND",
        zh: "与门",
        glyph: "&",
        bg: 0x112A3BFF,
        border: 0x1E4B66FF,
        fg: 0x7DD3FCFF,
    },
    LibEntry {
        kind: SymbolKind::Or,
        en: "OR",
        zh: "或门",
        glyph: "≥1",
        bg: 0x0F2E2CFF,
        border: 0x1B5A55FF,
        fg: 0x5EEAD4FF,
    },
    LibEntry {
        kind: SymbolKind::Xor,
        en: "XOR",
        zh: "异或门",
        glyph: "=1",
        bg: 0x2A2312FF,
        border: 0x5C4A1AFF,
        fg: 0xFCD34DFF,
    },
    LibEntry {
        kind: SymbolKind::Not,
        en: "NOT",
        zh: "非门",
        glyph: "¬",
        bg: 0x2A1E36FF,
        border: 0x523470FF,
        fg: 0xC4B5FDFF,
    },
    LibEntry {
        kind: SymbolKind::Dff,
        en: "DFF",
        zh: "D 触发器",
        glyph: "D",
        bg: 0x311C27FF,
        border: 0x63324AFF,
        fg: 0xFDA4AFFF,
    },
];

fn kind_en(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::And => "AND",
        SymbolKind::Or => "OR",
        SymbolKind::Xor => "XOR",
        SymbolKind::Not => "NOT",
        SymbolKind::Dff => "DFF",
    }
}

fn kind_zh(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::And => "与门",
        SymbolKind::Or => "或门",
        SymbolKind::Xor => "异或门",
        SymbolKind::Not => "非门",
        SymbolKind::Dff => "D 触发器",
    }
}

fn kind_glyph(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::And => "&",
        SymbolKind::Or => "≥1",
        SymbolKind::Xor => "=1",
        SymbolKind::Not => "¬",
        SymbolKind::Dff => "D",
    }
}

fn logic_label(logic: Logic) -> &'static str {
    match logic {
        Logic::Low => "低电平 Low",
        Logic::High => "高电平 High",
        Logic::Unknown => "未知 Unknown",
        Logic::HighZ => "高阻 High-Z",
    }
}

fn fmt_usize(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

// ---------------------------------------------------------------------------
// .dig import / export (basic subset for the spike)
// ---------------------------------------------------------------------------

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn xml_unescape(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn export_dig(scene: &Scene) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<circuit>\n  <version>2</version>\n  <attributes/>\n  <visualElements>\n");
    for s in &scene.symbols {
        let element = match s.kind {
            SymbolKind::And => "And",
            SymbolKind::Or => "Or",
            SymbolKind::Xor => "Xor",
            SymbolKind::Not => "Not",
            SymbolKind::Dff => "DFF",
        };
        out.push_str("    <visualElement>\n");
        out.push_str(&format!("      <elementName>{element}</elementName>\n"));
        out.push_str("      <elementAttributes>\n        <entry>\n          <string>Label</string>\n");
        out.push_str(&format!(
            "          <string>{}</string>\n",
            xml_escape(&s.name)
        ));
        out.push_str("        </entry>\n      </elementAttributes>\n");
        out.push_str(&format!(
            "      <pos x=\"{}\" y=\"{}\"/>\n",
            s.pos.x.round() as i64,
            s.pos.y.round() as i64
        ));
        out.push_str("    </visualElement>\n");
    }
    out.push_str("  </visualElements>\n  <wires>\n");
    for w in &scene.wires {
        out.push_str("    <wire>\n");
        for (i, p) in w.points().iter().enumerate() {
            out.push_str(&format!(
                "      <p{} x=\"{}\" y=\"{}\"/>\n",
                i + 1,
                p.x.round() as i64,
                p.y.round() as i64
            ));
        }
        out.push_str("    </wire>\n");
    }
    out.push_str("  </wires>\n  <measurementOrdering/>\n</circuit>\n");
    out
}

fn find_blocks<'a>(text: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start..];
        let Some(gt) = after.find('>') else {
            break;
        };
        let next_ch = after[open.len()..].chars().next().unwrap_or('>');
        if next_ch != '>' && !next_ch.is_whitespace() {
            rest = &rest[start + open.len()..];
            continue;
        }
        if after[..=gt].ends_with("/>") {
            rest = &after[gt + 1..];
            continue;
        }
        let body_start = gt + 1;
        let Some(end_rel) = after[body_start..].find(&close) else {
            break;
        };
        out.push(&after[body_start..body_start + end_rel]);
        rest = &after[body_start + end_rel + close.len()..];
    }
    out
}

fn tag_text<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = block.find(&open)? + open.len();
    let end = block[start..].find(&close)? + start;
    Some(block[start..end].trim())
}

fn xml_attr(fragment: &str, attr: &str) -> Option<f32> {
    let needle = format!("{attr}=\"");
    let start = fragment.find(&needle)? + needle.len();
    let end = fragment[start..].find('"')? + start;
    fragment[start..end].trim().parse::<f32>().ok()
}

/// Extract the first `<tag ... />` element inside `block`, returning its body.
fn find_self_closing<'a>(block: &'a str, tag: &str) -> Option<&'a str> {
    let needle = format!("<{tag}");
    let mut offset = 0usize;
    while let Some(rel) = block[offset..].find(&needle) {
        let start = offset + rel;
        let after = &block[start..];
        let next_ch = after[needle.len()..].chars().next().unwrap_or('>');
        if next_ch == '>' || next_ch.is_whitespace() || next_ch == '/' {
            let end = after.find('>')?;
            return Some(&after[..end]);
        }
        offset = start + needle.len();
    }
    None
}

fn parse_kind(name: &str) -> Option<SymbolKind> {
    let normalized: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    match normalized.as_str() {
        "and" | "andgate" => Some(SymbolKind::And),
        "or" | "orgate" => Some(SymbolKind::Or),
        "xor" | "xorgate" => Some(SymbolKind::Xor),
        "not" | "notgate" | "inv" | "inverter" => Some(SymbolKind::Not),
        "dff" | "dffgate" | "flipflop" | "dflipflop" | "dffs" => Some(SymbolKind::Dff),
        _ => None,
    }
}

/// Tolerant parser for the basic subset of Digital's `.dig` XML: gate symbols
/// with a `Label` entry and polyline wires. Unknown elements are skipped.
fn parse_dig(text: &str) -> (Vec<Symbol>, Vec<Wire>) {
    let mut symbols = Vec::new();
    for block in find_blocks(text, "visualElement") {
        let Some(element_name) = tag_text(block, "elementName") else {
            continue;
        };
        let Some(kind) = parse_kind(element_name) else {
            continue;
        };
        let pos = find_self_closing(block, "pos")
            .and_then(|frag| Some((xml_attr(frag, "x")?, xml_attr(frag, "y")?)));
        let Some((x, y)) = pos else {
            continue;
        };
        // Label entry: `<string>Label</string>` followed by the value string.
        let mut name = format!("U{:04}", symbols.len() + 1);
        if let Some(label_idx) = block.find("<string>Label</string>") {
            let after = &block[label_idx + "<string>Label</string>".len()..];
            if let Some(start) = after.find("<string>") {
                let value_start = start + "<string>".len();
                if let Some(end) = after[value_start..].find("</string>") {
                    let value = xml_unescape(after[value_start..value_start + end].trim());
                    if !value.is_empty() {
                        name = value;
                    }
                }
            }
        }
        symbols.push(Symbol {
            kind,
            pos: Vec2::new(x, y),
            name,
            state: Logic::Low,
            selected: false,
        });
    }

    let mut wires = Vec::new();
    for block in find_blocks(text, "wire") {
        let mut pts: Vec<Vec2> = Vec::new();
        for i in 1..=8 {
            let tag = format!("p{i}");
            let Some(frag) = find_self_closing(block, &tag) else {
                break;
            };
            if let (Some(x), Some(y)) = (xml_attr(frag, "x"), xml_attr(frag, "y")) {
                pts.push(Vec2::new(x, y));
            }
        }
        if pts.len() < 2 {
            continue;
        }
        if pts.len() > 4 {
            let last = pts[pts.len() - 1];
            let second_last = pts[pts.len() - 2];
            pts = vec![pts[0], pts[1], second_last, last];
        }
        let mut arr = [Vec2::ZERO; 4];
        for (slot, p) in arr.iter_mut().zip(pts.iter()) {
            *slot = *p;
        }
        wires.push(Wire {
            pts: arr,
            n: pts.len() as u8,
            state: Logic::HighZ,
            pulse: PULSE_STATIC,
        });
    }
    (symbols, wires)
}

fn parse_symbols_text(text: &str) -> Option<Vec<Symbol>> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "DIGITAL-RS v1" {
        return None;
    }
    let mut out = Vec::new();
    for line in lines {
        let mut parts = line.splitn(4, '\t');
        let kind = parse_kind(parts.next()?)?;
        let x = parts.next()?.trim().parse::<f32>().ok()?;
        let y = parts.next()?.trim().parse::<f32>().ok()?;
        let name = parts.next().unwrap_or("").to_owned();
        out.push(Symbol {
            kind,
            pos: Vec2::new(x, y),
            name,
            state: Logic::Low,
            selected: false,
        });
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn main() {
    application().run(|cx: &mut App| {
        text_input::bind_text_input_keys(cx);

        // 1320x680 logical px fits a 1920x1080 @125% display (1536x864 logical).
        let window_size = size(px(1320.), px(680.));
        let bounds = Bounds::centered(None, window_size, cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Digital-RS · GPUI Canvas Spike".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(1000.), px(580.))),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| DigitalApp::new(window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
