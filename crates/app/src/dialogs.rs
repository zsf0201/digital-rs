//! GPUI overlay dialogs (command palette, settings, shortcuts, about) and toast box.
//!
//! All surfaces use the shared [`crate::skin`] glass primitives so the modern
//! themes (Clear / Frost) and the classic themes stay visually consistent.

use digital_ui::{Language, Theme, ThemeChoice, ThemeId, ThemeTokens, icon, t, theme_spec};
use gpui::{
    Context, Div, EventEmitter, Focusable, FontWeight, KeyDownEvent, MouseButton, Rgba,
    SharedString, Stateful, Subscription, Window, div, prelude::*, px,
};

use crate::palette_state::{PaletteAction, PaletteGroup, PaletteRow};
use crate::shortcuts::SHORTCUT_GROUPS;
use crate::skin;
use crate::text_input::{TextInput, TextInputEvent};
use crate::toast::{Toast, ToastAction, ToastTone};

/// Wraps selection around `len` items. Returns `0` when `len == 0`.
fn step_selection(current: usize, len: usize, forward: bool) -> usize {
    if len == 0 {
        return 0;
    }
    let current = current.min(len - 1);
    if forward {
        (current + 1) % len
    } else if current == 0 {
        len - 1
    } else {
        current - 1
    }
}

fn theme_name_key(id: ThemeId) -> &'static str {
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

fn toast_tone_color(tokens: &ThemeTokens, tone: ToastTone) -> Rgba {
    match tone {
        ToastTone::Info => tokens.info,
        ToastTone::Ok => tokens.ok,
        ToastTone::Warn => tokens.warn,
        ToastTone::Err => tokens.err,
    }
}

/// Shared hover-state listener for dialog-local spring animations.
macro_rules! hover_listener_fn {
    () => {
        fn hover_listener(
            &self,
            cx: &mut Context<Self>,
            key: u64,
        ) -> impl Fn(&bool, &mut Window, &mut gpui::App) + 'static {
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
    };
}

/// Style a stateful button with the modern glass look and spring hover.
fn style_button(
    el: Stateful<Div>,
    key: u64,
    theme: &Theme,
    primary: bool,
    hovered: bool,
) -> gpui::SpringAnimationElement<Stateful<Div>> {
    let t = &theme.tokens;
    let (bg, fg, border, hover_bg, hover_fg, hover_border) = if primary {
        (
            t.accent,
            t.accent_ink,
            t.accent,
            skin::mix(t.accent, t.ink, 0.14),
            t.accent_ink,
            t.accent,
        )
    } else {
        (t.raised, t.ink, t.line, t.hover, t.ink, t.line_strong)
    };
    let el = el
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .h(px(theme.layout.control))
        .px(px(12.0))
        .rounded(px(theme.radii.sm))
        .border_1()
        .bg(bg)
        .border_color(border)
        .text_color(fg)
        .text_size(px(theme.sizes.sm))
        .font_weight(FontWeight::MEDIUM)
        .shadow(skin::shadow_sm(theme))
        .cursor_pointer()
        .active(move |s| s.opacity(0.82));
    skin::spring_hover(
        el,
        key,
        hovered,
        bg,
        hover_bg,
        border,
        hover_border,
        fg,
        hover_fg,
    )
}

fn kbd_chip(text: impl Into<SharedString>, theme: &Theme) -> Div {
    let t = &theme.tokens;
    div()
        .px(px(5.0))
        .py(px(1.0))
        .rounded(px(theme.radii.xs))
        .bg(skin::alpha(t.ink, 0.06))
        .border_1()
        .border_color(skin::alpha(t.ink, 0.10))
        .font_family(theme.fonts.mono.clone())
        .text_size(px(theme.sizes.xs - 1.0))
        .text_color(t.ink2)
        .child(text.into())
}

fn dialog_header(title: impl Into<SharedString>, theme: &Theme, close: impl IntoElement) -> Div {
    let t = &theme.tokens;
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(theme.radii.sm))
        .child(
            div()
                .text_size(px(theme.sizes.md))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.ink)
                .child(title.into()),
        )
        .child(close)
}

// ---------------------------------------------------------------------------
// Command palette
// ---------------------------------------------------------------------------

pub enum PaletteDialogEvent {
    Close,
    Execute(PaletteAction),
    QueryChanged(String),
}

pub struct CommandPaletteDialog {
    lang: Language,
    input: gpui::Entity<TextInput>,
    rows: Vec<PaletteRow>,
    query: String,
    selected: usize,
    hovered: Option<u64>,
    _subscription: Subscription,
}

impl EventEmitter<PaletteDialogEvent> for CommandPaletteDialog {}

impl CommandPaletteDialog {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let placeholder = t(lang, "palette.placeholder");
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            input.set_frameless(true, cx);
            input
        });
        let subscription = cx.subscribe(&input, |this, _input, event, cx| match event {
            TextInputEvent::Changed(query) => {
                this.query = query.clone();
                this.selected = 0;
                cx.emit(PaletteDialogEvent::QueryChanged(query.clone()));
                cx.notify();
            }
            TextInputEvent::Submitted(_) => {
                if let Some(action) = this.selected_action() {
                    cx.emit(PaletteDialogEvent::Execute(action));
                }
            }
        });
        Self {
            lang,
            input,
            rows: Vec::new(),
            query: String::new(),
            selected: 0,
            hovered: None,
            _subscription: subscription,
        }
    }

    hover_listener_fn!();

    pub fn set_rows(&mut self, rows: Vec<PaletteRow>, cx: &mut Context<Self>) {
        self.rows = rows;
        if self.selected >= self.rows.len() {
            self.selected = 0;
        }
        cx.notify();
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        let placeholder = t(lang, "palette.placeholder");
        self.input
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        cx.notify();
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    pub fn selected_action(&self) -> Option<PaletteAction> {
        self.rows.get(self.selected).map(|row| row.action.clone())
    }

    pub fn focus_input(&self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    /// Focus handle of the palette's search input.
    pub fn input_focus_handle(&self, cx: &gpui::App) -> gpui::FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.clear();
        self.selected = 0;
        self.input
            .update(cx, |input, cx| input.set_content("", window, cx));
        self.focus_input(window, cx);
        cx.emit(PaletteDialogEvent::QueryChanged(String::new()));
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => {
                self.selected = step_selection(self.selected, self.rows.len(), false);
                cx.stop_propagation();
                cx.notify();
            }
            "down" => {
                self.selected = step_selection(self.selected, self.rows.len(), true);
                cx.stop_propagation();
                cx.notify();
            }
            "escape" => {
                cx.stop_propagation();
                cx.emit(PaletteDialogEvent::Close);
            }
            "enter" | "return" => {
                if let Some(action) = self.selected_action() {
                    cx.stop_propagation();
                    cx.emit(PaletteDialogEvent::Execute(action));
                }
            }
            _ => {}
        }
    }

    fn render_row(
        &self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let row = &self.rows[index];
        let selected = index == self.selected;
        let action = row.action.clone();
        let key = skin::hover_key(&format!("palette-row-{index}"));
        let hovered = self.hovered == Some(key);
        let base_bg = if selected {
            tokens.accent
        } else {
            skin::alpha(tokens.raised, 0.0)
        };
        let base_border = if selected {
            tokens.accent
        } else {
            skin::alpha(tokens.line, 0.0)
        };
        let label_color = if selected {
            tokens.accent_ink
        } else {
            tokens.ink
        };
        let detail_color = if selected {
            skin::alpha(tokens.accent_ink, 0.78)
        } else {
            tokens.ink3
        };

        let mut left = div().flex().flex_col().flex_1().min_w(px(0.)).child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::MEDIUM)
                .text_color(label_color)
                .truncate()
                .child(row.label.clone()),
        );
        if !row.detail.is_empty() {
            left = left.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(detail_color)
                    .truncate()
                    .child(row.detail.clone()),
            );
        }

        let mut right = div().flex().items_center().gap_2().flex_shrink_0();
        if !row.shortcut.is_empty() {
            right = right.child(if selected {
                div()
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(theme.radii.xs))
                    .bg(skin::alpha(tokens.accent_ink, 0.22))
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs - 1.0))
                    .text_color(tokens.accent_ink)
                    .child(row.shortcut.clone())
            } else {
                kbd_chip(row.shortcut.clone(), &theme)
            });
        }

        let el = div()
            .id(("palette-row", index))
            .flex()
            .flex_row()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap_2()
            .px(px(10.0))
            .py(px(4.0))
            .min_h(px(theme.layout.row))
            .rounded(px(theme.radii.sm))
            .border_1()
            .bg(base_bg)
            .border_color(base_border)
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _window, cx| {
                    this.selected = index;
                    cx.emit(PaletteDialogEvent::Execute(action.clone()));
                    cx.notify();
                }),
            )
            .child(left)
            .child(right);
        skin::spring_hover(
            el,
            key,
            hovered,
            base_bg,
            if selected {
                tokens.accent
            } else {
                tokens.hover
            },
            base_border,
            if selected {
                tokens.accent
            } else {
                skin::alpha(tokens.line, 0.0)
            },
            label_color,
            label_color,
        )
    }
}

impl Render for CommandPaletteDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let mut list = div()
            .id("palette-list")
            .flex()
            .flex_col()
            .gap(px(1.0))
            .p(px(6.0))
            .max_h(px(theme.layout.row * 14.))
            .overflow_y_scroll();

        if self.rows.is_empty() {
            list = list.child(
                div()
                    .px(px(10.0))
                    .py(px(theme.sizes.lg))
                    .text_size(px(theme.sizes.sm))
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "palette.empty")),
            );
        } else {
            let mut prev_group: Option<PaletteGroup> = None;
            for index in 0..self.rows.len() {
                let group = self.rows[index].group;
                if prev_group != Some(group) {
                    list = list.child(
                        div()
                            .px(px(10.0))
                            .pt(px(8.0))
                            .pb(px(2.0))
                            .text_size(px(theme.sizes.xs - 1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink3)
                            .child(group.label(self.lang)),
                    );
                    prev_group = Some(group);
                }
                list = list.child(self.render_row(index, cx));
            }
        }

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width))
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key_down))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(16.0))
                    .h(px(48.0))
                    .child(icon("magnifyingglass", 16.0, tokens.ink3))
                    .child(div().flex_1().min_w(px(0.)).child(self.input.clone()))
                    .child(kbd_chip("Esc", &theme)),
            )
            .child(div().h(px(1.)).bg(tokens.line))
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(14.0))
                    .py(px(6.0))
                    .border_t_1()
                    .border_color(tokens.line)
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "palette.hint"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(kbd_chip("↑↓", &theme))
                            .child(kbd_chip("Enter", &theme)),
                    ),
            )
    }
}

// ---------------------------------------------------------------------------
// Settings dialog
// ---------------------------------------------------------------------------

pub enum SettingsDialogEvent {
    Close,
    SelectThemeChoice(ThemeChoice),
    SelectLanguage(Language),
    ToggleGrid(bool),
}

pub struct SettingsDialog {
    choice: ThemeChoice,
    active: ThemeId,
    lang: Language,
    show_grid: bool,
    reduce_motion: bool,
    hovered: Option<u64>,
}

impl EventEmitter<SettingsDialogEvent> for SettingsDialog {}

impl SettingsDialog {
    pub fn new(
        choice: ThemeChoice,
        active: ThemeId,
        lang: Language,
        show_grid: bool,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.notify();
        Self {
            choice,
            active,
            lang,
            show_grid,
            reduce_motion,
            hovered: None,
        }
    }

    hover_listener_fn!();

    pub fn update_state(
        &mut self,
        choice: ThemeChoice,
        active: ThemeId,
        lang: Language,
        show_grid: bool,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) {
        self.choice = choice;
        self.active = active;
        self.lang = lang;
        self.show_grid = show_grid;
        self.reduce_motion = reduce_motion;
        cx.notify();
    }

    fn render_theme_card(
        &self,
        id: ThemeId,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let card_choice = ThemeChoice::from_theme(id);
        let selected = self.choice == card_choice;
        let is_active = self.active == id;
        let spec = theme_spec(id);
        let pt = &spec.tokens;
        let key = skin::hover_key(&format!("theme-card-{id:?}"));
        let hovered = self.hovered == Some(key);
        let base_bg = if selected {
            tokens.accent_soft
        } else {
            skin::alpha(tokens.raised, 0.75)
        };
        let base_border = if selected { tokens.accent } else { tokens.line };
        let base_fg = if selected { tokens.accent } else { tokens.ink };

        let preview = div()
            .relative()
            .h(px(theme.sizes.xxl * 1.2))
            .w_full()
            .rounded(px(theme.radii.md))
            .bg(pt.bg)
            .border_1()
            .border_color(skin::alpha(pt.line, 0.9))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top(px(6.))
                    .left(px(6.))
                    .right(px(6.))
                    .h(px(10.))
                    .rounded(px(3.))
                    .bg(skin::alpha(pt.glass_strong, 0.9))
                    .border_1()
                    .border_color(pt.glass_border),
            )
            .child(
                div()
                    .absolute()
                    .top(px(22.))
                    .left(px(6.))
                    .w(px(26.))
                    .h(px(6.))
                    .rounded(px(3.))
                    .bg(pt.accent),
            )
            .child(
                div()
                    .absolute()
                    .top(px(22.))
                    .left(px(38.))
                    .w(px(18.))
                    .h(px(6.))
                    .rounded(px(3.))
                    .bg(skin::alpha(pt.ink, 0.35)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(6.))
                    .right(px(6.))
                    .w(px(10.))
                    .h(px(10.))
                    .rounded_full()
                    .bg(pt.accent),
            );

        let el = div()
            .id(SharedString::from(format!("theme-card-{id:?}")))
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .gap(px(6.0))
            .p(px(6.0))
            .rounded(px(theme.radii.md))
            .border_1()
            .bg(base_bg)
            .border_color(base_border)
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _window, cx| {
                    this.choice = card_choice;
                    cx.emit(SettingsDialogEvent::SelectThemeChoice(card_choice));
                    cx.notify();
                }),
            )
            .child(preview)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(base_fg)
                            .truncate()
                            .child(t(self.lang, theme_name_key(id))),
                    )
                    .when(is_active, |d| {
                        d.child(div().w(px(6.)).h(px(6.)).rounded_full().bg(tokens.accent))
                    }),
            );
        skin::spring_hover(
            el,
            key,
            hovered,
            base_bg,
            tokens.hover,
            base_border,
            if selected {
                tokens.accent
            } else {
                tokens.line_strong
            },
            base_fg,
            tokens.ink,
        )
    }

    fn render_system_row(
        &self,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let selected = self.choice == ThemeChoice::System;
        let key = skin::hover_key("theme-system");
        let hovered = self.hovered == Some(key);
        let base_bg = if selected {
            tokens.accent_soft
        } else {
            skin::alpha(tokens.raised, 0.75)
        };
        let base_border = if selected { tokens.accent } else { tokens.line };
        let base_fg = if selected { tokens.accent } else { tokens.ink };
        let el = div()
            .id("theme-system")
            .flex()
            .items_center()
            .justify_between()
            .px(px(theme.sizes.md))
            .h(px(theme.layout.control + 8.0))
            .rounded(px(theme.radii.md))
            .border_1()
            .bg(base_bg)
            .border_color(base_border)
            .text_size(px(theme.sizes.sm))
            .text_color(base_fg)
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _window, cx| {
                    this.choice = ThemeChoice::System;
                    cx.emit(SettingsDialogEvent::SelectThemeChoice(ThemeChoice::System));
                    cx.notify();
                }),
            )
            .child(t(self.lang, "settings.theme_system"))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(self.lang, theme_name_key(self.active))),
            );
        skin::spring_hover(
            el,
            key,
            hovered,
            base_bg,
            tokens.hover,
            base_border,
            tokens.line_strong,
            base_fg,
            tokens.ink,
        )
    }

    fn render_toggle(
        &self,
        id: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> gpui::SpringAnimationElement<Stateful<Div>> {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let key = skin::hover_key(id);
        let hovered = self.hovered == Some(key);
        let track_w = 38.0;
        let knob = 18.0;
        let pad = 2.0;
        let travel = track_w - knob - pad * 2.0;
        let target = if on { pad + travel } else { pad };
        let off_track = skin::alpha(tokens.ink, 0.16);
        let knob_el = div()
            .absolute()
            .top(px(pad))
            .left(px(target))
            .w(px(knob))
            .h(px(knob))
            .rounded_full()
            .bg(tokens.accent_ink)
            .shadow(skin::shadow_sm(&theme));
        let el = div()
            .id(id)
            .relative()
            .flex_shrink_0()
            .w(px(track_w))
            .h(px(knob + pad * 2.0))
            .rounded_full()
            .bg(if on { tokens.accent } else { off_track })
            .cursor_pointer()
            .on_hover(self.hover_listener(cx, key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _window, cx| {
                    on_click(this, cx);
                    cx.notify();
                }),
            )
            .child(skin::spring_left(knob_el, key, target, target));
        skin::spring_colors(
            el,
            key,
            hovered,
            if on { tokens.accent } else { off_track },
            if on {
                skin::mix(tokens.accent, tokens.ink, 0.1)
            } else {
                skin::alpha(tokens.ink, 0.24)
            },
            skin::alpha(tokens.line, 0.0),
            skin::alpha(tokens.line, 0.0),
            tokens.ink,
            tokens.ink,
        )
    }

    fn render_grid_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let toggle = self.render_toggle("toggle-grid", self.show_grid, cx, |this, cx| {
            this.show_grid = !this.show_grid;
            cx.emit(SettingsDialogEvent::ToggleGrid(this.show_grid));
        });
        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(theme.sizes.md))
            .py(px(theme.radii.sm))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.raised)
            .child(
                div()
                    .text_size(px(theme.sizes.sm))
                    .text_color(tokens.ink)
                    .child(t(self.lang, "settings.show_grid")),
            )
            .child(toggle)
    }

    fn render_reduce_motion_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let toggle = self.render_toggle(
            "toggle-reduce-motion",
            self.reduce_motion,
            cx,
            |_this, _cx| {},
        );
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.radii.sm))
            .px(px(theme.sizes.md))
            .py(px(theme.radii.sm))
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(tokens.line)
            .bg(tokens.raised)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .text_color(tokens.ink)
                            .child(t(self.lang, "settings.reduce_motion")),
                    )
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(t(self.lang, "settings.reduce_motion_hint")),
                    ),
            )
            .child(toggle)
    }

    fn render_language_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let mut lang_button = |id: &'static str, lang: Language, label_key: &'static str| {
            let selected = self.lang == lang;
            let key = skin::hover_key(id);
            let hovered = self.hovered == Some(key);
            let base_bg = if selected {
                tokens.surface
            } else {
                skin::alpha(tokens.ink, 0.0)
            };
            let base_border = if selected {
                tokens.line
            } else {
                skin::alpha(tokens.line, 0.0)
            };
            let base_fg = if selected { tokens.ink } else { tokens.ink2 };
            let el = div()
                .id(id)
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .h(px(24.0))
                .rounded(px(theme.radii.xs + 1.0))
                .border_1()
                .bg(base_bg)
                .border_color(base_border)
                .text_size(px(theme.sizes.sm))
                .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                .text_color(base_fg)
                .cursor_pointer()
                .on_hover(self.hover_listener(cx, key))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _window, cx| {
                        this.lang = lang;
                        cx.emit(SettingsDialogEvent::SelectLanguage(lang));
                        cx.notify();
                    }),
                )
                .child(t(self.lang, label_key));
            skin::spring_hover(
                el,
                key,
                hovered,
                base_bg,
                if selected {
                    tokens.surface
                } else {
                    tokens.hover
                },
                base_border,
                tokens.line,
                base_fg,
                tokens.ink,
            )
        };

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "settings.language")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(2.0))
                    .p(px(2.0))
                    .rounded(px(theme.radii.sm))
                    .bg(skin::alpha(tokens.ink, 0.06))
                    .child(lang_button("lang-zh", Language::Zh, "settings.language_zh"))
                    .child(lang_button("lang-en", Language::En, "settings.language_en")),
            )
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let mut modern = div().flex().flex_row().gap(px(theme.radii.sm));
        for id in [
            ThemeId::ClearLight,
            ThemeId::ClearDark,
            ThemeId::FrostLight,
            ThemeId::FrostDark,
        ] {
            modern = modern.child(self.render_theme_card(id, cx));
        }
        let mut classic = div().flex().flex_row().gap(px(theme.radii.sm));
        for id in [
            ThemeId::Inkline,
            ThemeId::Graphite,
            ThemeId::Blueprint,
            ThemeId::Phosphor,
        ] {
            classic = classic.child(self.render_theme_card(id, cx));
        }

        let close_key = skin::hover_key("settings-close");
        let close_hovered = self.hovered == Some(close_key);
        let close = div()
            .id("settings-close")
            .on_hover(self.hover_listener(cx, close_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _window, cx| {
                    cx.emit(SettingsDialogEvent::Close);
                }),
            )
            .child(t(self.lang, "dialog.close"));

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width + theme.sizes.xxl))
            .max_h(px(theme.layout.row * 26.))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.radii.md))
                    .p(px(theme.sizes.lg))
                    .child(dialog_header(
                        t(self.lang, "dialog.settings_title"),
                        &theme,
                        style_button(close, close_key, &theme, false, close_hovered),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(theme.radii.xs + 2.0))
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(tokens.ink3)
                                    .child(t(self.lang, "theme.group_modern")),
                            )
                            .child(modern)
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(tokens.ink3)
                                    .pt(px(theme.radii.xs))
                                    .child(t(self.lang, "theme.group_classic")),
                            )
                            .child(classic)
                            .child(self.render_system_row(cx))
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(tokens.ink3)
                                    .child(t(self.lang, "settings.theme_hint")),
                            ),
                    )
                    .child(self.render_grid_row(cx))
                    .child(self.render_reduce_motion_row(cx))
                    .child(self.render_language_row(cx))
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(t(self.lang, "settings.about_body")),
                    ),
            )
    }
}

// ---------------------------------------------------------------------------
// Shortcuts dialog
// ---------------------------------------------------------------------------

pub enum ShortcutsDialogEvent {
    Close,
}

pub struct ShortcutsDialog {
    lang: Language,
    hovered: Option<u64>,
}

impl EventEmitter<ShortcutsDialogEvent> for ShortcutsDialog {}

impl ShortcutsDialog {
    pub fn new(lang: Language, _cx: &mut Context<Self>) -> Self {
        Self {
            lang,
            hovered: None,
        }
    }

    hover_listener_fn!();

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }
}

impl Render for ShortcutsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let mut body = div()
            .id("shortcuts-scroll")
            .flex()
            .flex_col()
            .gap(px(theme.radii.md))
            .max_h(px(theme.layout.row * 16.))
            .overflow_y_scroll();

        for group in SHORTCUT_GROUPS {
            let mut group_div = div().flex().flex_col().gap(px(2.)).child(
                div()
                    .px(px(6.0))
                    .pb(px(2.))
                    .text_size(px(theme.sizes.xs - 1.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink3)
                    .child(group.title(self.lang)),
            );
            for row in group.rows {
                group_div = group_div.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(theme.radii.md))
                        .min_h(px(theme.layout.row))
                        .px(px(6.0))
                        .rounded(px(theme.radii.sm))
                        .hover(move |s| s.bg(skin::alpha(tokens.hover, 0.7)))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(theme.sizes.sm))
                                .text_color(tokens.ink)
                                .child(group.label(row, self.lang)),
                        )
                        .child(kbd_chip(row.keys, &theme)),
                );
            }
            body = body.child(group_div);
        }

        let close_key = skin::hover_key("shortcuts-close");
        let close_hovered = self.hovered == Some(close_key);
        let close = div()
            .id("shortcuts-close")
            .on_hover(self.hover_listener(cx, close_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _window, cx| {
                    cx.emit(ShortcutsDialogEvent::Close);
                }),
            )
            .child(t(self.lang, "dialog.close"));

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width))
            .overflow_hidden()
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(ShortcutsDialogEvent::Close);
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.radii.md))
                    .p(px(theme.sizes.lg))
                    .child(dialog_header(
                        t(self.lang, "shortcuts.title"),
                        &theme,
                        style_button(close, close_key, &theme, false, close_hovered),
                    ))
                    .child(body),
            )
    }
}

// ---------------------------------------------------------------------------
// About dialog
// ---------------------------------------------------------------------------

pub enum AboutDialogEvent {
    Close,
}

pub struct AboutDialog {
    lang: Language,
    hovered: Option<u64>,
}

impl EventEmitter<AboutDialogEvent> for AboutDialog {}

impl AboutDialog {
    pub fn new(lang: Language, _cx: &mut Context<Self>) -> Self {
        Self {
            lang,
            hovered: None,
        }
    }

    hover_listener_fn!();

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }
}

impl Render for AboutDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let close_key = skin::hover_key("about-close");
        let close_hovered = self.hovered == Some(close_key);
        let close = div()
            .id("about-close")
            .on_hover(self.hover_listener(cx, close_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _window, cx| {
                    cx.emit(AboutDialogEvent::Close);
                }),
            )
            .child(t(self.lang, "dialog.close"));

        let ok_key = skin::hover_key("about-ok");
        let ok_hovered = self.hovered == Some(ok_key);
        let ok = div()
            .id("about-ok")
            .on_hover(self.hover_listener(cx, ok_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _window, cx| {
                    cx.emit(AboutDialogEvent::Close);
                }),
            )
            .child(t(self.lang, "dialog.ok"));

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * 0.75))
            .overflow_hidden()
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(AboutDialogEvent::Close);
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.radii.md))
                    .p(px(theme.sizes.lg))
                    .child(div().flex().justify_end().child(style_button(
                        close,
                        close_key,
                        &theme,
                        false,
                        close_hovered,
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.0))
                            .pt(px(4.0))
                            .child(
                                div()
                                    .w(px(64.0))
                                    .h(px(64.0))
                                    .rounded(px(theme.radii.lg))
                                    .bg(tokens.accent)
                                    .shadow(skin::shadow_md(&theme))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .font_family(theme.fonts.display.clone())
                                    .text_size(px(theme.sizes.xl))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.accent_ink)
                                    .child("D"),
                            )
                            .child(
                                div()
                                    .text_size(px(theme.sizes.lg))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.ink)
                                    .child(t(self.lang, "app.title")),
                            )
                            .child(
                                div()
                                    .text_size(px(theme.sizes.sm))
                                    .text_color(tokens.ink2)
                                    .child(t(self.lang, "app.subtitle")),
                            )
                            .child(
                                div()
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(tokens.ink3)
                                    .child(t(self.lang, "settings.about_version")),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .text_color(tokens.ink2)
                            .child(t(self.lang, "settings.about_body")),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .child(style_button(ok, ok_key, &theme, true, ok_hovered)),
                    ),
            )
    }
}

// ---------------------------------------------------------------------------
// Toast box
// ---------------------------------------------------------------------------

pub fn toast_box(theme: &Theme, toast: &Toast, lang: Language) -> impl IntoElement {
    let tokens = &theme.tokens;
    let tone = toast_tone_color(tokens, toast.tone);
    let glyph = match toast.tone {
        ToastTone::Info => "info.circle",
        ToastTone::Ok => "checkmark.circle",
        ToastTone::Warn => "exclamationmark.triangle",
        ToastTone::Err => "xmark.octagon",
    };
    let mut box_div = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(10.0))
        .w(px(300.0))
        .px(px(12.0))
        .py(px(10.0))
        .bg(tokens.glass_strong)
        .border_1()
        .border_color(tokens.glass_border)
        .rounded(px(theme.radii.md))
        .shadow(skin::shadow_lg(theme))
        .overflow_hidden()
        .child(icon(glyph, 16.0, tone))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_size(px(theme.sizes.sm))
                .text_color(tokens.ink)
                .child(toast.message.clone()),
        );

    if toast.action == ToastAction::Undo {
        box_div = box_div.child(
            div()
                .flex_shrink_0()
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(theme.radii.sm))
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tokens.accent)
                .child(t(lang, "toast.undo")),
        );
    }

    box_div
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_ui::STRINGS;

    #[test]
    fn selection_steps_wrap_and_handle_empty() {
        assert_eq!(step_selection(0, 0, true), 0);
        assert_eq!(step_selection(5, 0, false), 0);
        assert_eq!(step_selection(0, 3, true), 1);
        assert_eq!(step_selection(2, 3, true), 0);
        assert_eq!(step_selection(0, 3, false), 2);
        assert_eq!(step_selection(1, 3, false), 0);
        assert_eq!(step_selection(99, 3, true), 0);
    }

    #[test]
    fn theme_keys_and_choices_resolve_to_defined_strings() {
        let known: Vec<&str> = STRINGS.iter().map(|(k, _, _)| *k).collect();
        for id in ThemeId::ALL {
            let key = theme_name_key(id);
            assert!(known.contains(&key), "{key}");
            assert_eq!(ThemeChoice::from_theme(id).fixed(), Some(id));
        }
    }

    #[test]
    fn toast_tones_map_to_distinct_theme_tokens() {
        let theme = Theme::from_id(ThemeId::Inkline);
        let info = toast_tone_color(&theme.tokens, ToastTone::Info);
        let ok = toast_tone_color(&theme.tokens, ToastTone::Ok);
        let warn = toast_tone_color(&theme.tokens, ToastTone::Warn);
        let err = toast_tone_color(&theme.tokens, ToastTone::Err);
        assert_eq!(info, theme.tokens.info);
        assert_eq!(ok, theme.tokens.ok);
        assert_eq!(warn, theme.tokens.warn);
        assert_eq!(err, theme.tokens.err);
        assert_ne!(ok, err);
    }
}
