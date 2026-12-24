//! GPUI overlay dialogs (command palette, settings, shortcuts, about) and toast box.

use digital_ui::{Language, Theme, ThemeChoice, ThemeId, ThemeTokens, t, theme_spec};
use gpui::{
    Context, Div, EventEmitter, Focusable, KeyDownEvent, MouseButton, Rgba, Subscription, Window,
    div, prelude::*, px,
};

use crate::palette_state::{PaletteAction, PaletteGroup, PaletteRow};
use crate::shortcuts::SHORTCUT_GROUPS;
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

fn close_button(lang: Language, theme: &Theme, label: &'static str, _id: &'static str) -> Div {
    div()
        .px_2()
        .py(px(theme.radii.xs))
        .rounded(px(theme.radii.sm))
        .border_1()
        .border_color(theme.tokens.line_control)
        .bg(theme.tokens.raised)
        .text_size(px(theme.sizes.xs))
        .text_color(theme.tokens.ink2)
        .cursor_pointer()
        .hover(|style| style.bg(theme.tokens.hover).text_color(theme.tokens.ink))
        .child(t(lang, label))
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
    _subscription: Subscription,
}

impl EventEmitter<PaletteDialogEvent> for CommandPaletteDialog {}

impl CommandPaletteDialog {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let placeholder = t(lang, "palette.placeholder");
        let input = cx.new(|cx| TextInput::new(placeholder, cx));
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
            _subscription: subscription,
        }
    }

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
            _ => {}
        }
    }

    fn render_row(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let row = &self.rows[index];
        let selected = index == self.selected;
        let action = row.action.clone();
        let left_border = if selected {
            tokens.accent
        } else {
            tokens.surface
        };
        let label_color = if selected { tokens.accent } else { tokens.ink };

        let mut left = div().flex().flex_col().flex_1().min_w(px(0.)).child(
            div()
                .text_size(px(theme.sizes.md))
                .text_color(label_color)
                .truncate()
                .child(row.label.clone()),
        );
        if !row.detail.is_empty() {
            left = left.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .truncate()
                    .child(row.detail.clone()),
            );
        }

        let mut right = div().flex().items_center().gap_2().flex_shrink_0();
        if !row.shortcut.is_empty() {
            right = right.child(
                div()
                    .px_1()
                    .rounded(px(theme.radii.xs))
                    .bg(tokens.raised)
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(row.shortcut.clone()),
            );
        }

        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .px_3()
            .py_1()
            .min_h(px(theme.layout.row))
            .border_l_2()
            .border_color(left_border)
            .bg(if selected {
                tokens.accent_soft
            } else {
                tokens.surface
            })
            .hover(|style| style.bg(tokens.hover))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _window, cx| {
                    this.selected = index;
                    cx.emit(PaletteDialogEvent::Execute(action.clone()));
                    cx.notify();
                }),
            )
            .child(left)
            .child(right)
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
            .max_h(px(theme.layout.row * 14.))
            .overflow_y_scroll();

        if self.rows.is_empty() {
            list = list.child(
                div()
                    .px_3()
                    .py_3()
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
                            .px_3()
                            .pt_2()
                            .pb_1()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(group.label(self.lang)),
                    );
                    prev_group = Some(group);
                }
                list = list.child(self.render_row(index, cx));
            }
        }

        div()
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width))
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.line)
            .rounded(px(theme.radii.lg))
            .overflow_hidden()
            .on_key_down(cx.listener(Self::on_key_down))
            .child(div().p_3().child(self.input.clone()))
            .child(div().border_t_1().border_color(tokens.line).child(list))
            .child(
                div()
                    .px_3()
                    .py_1()
                    .border_t_1()
                    .border_color(tokens.line)
                    .bg(tokens.raised)
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "palette.hint")),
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
        }
    }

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

    fn render_theme_card(&self, id: ThemeId, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let card_choice = ThemeChoice::from_theme(id);
        let selected = self.choice == card_choice;
        let is_active = self.active == id;
        let spec = theme_spec(id);

        let mut swatches = div().flex().flex_row().gap_1();
        for color in [
            spec.tokens.surface,
            spec.tokens.accent,
            spec.tokens.accent_soft,
            spec.tokens.ink,
        ] {
            swatches = swatches.child(
                div()
                    .w(px(theme.sizes.md))
                    .h(px(theme.sizes.md))
                    .rounded(px(theme.radii.xs))
                    .border_1()
                    .border_color(spec.tokens.line_control)
                    .bg(color),
            );
        }

        div()
            .flex()
            .flex_col()
            .flex_1()
            .gap_2()
            .p_2()
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(if selected {
                tokens.accent
            } else {
                tokens.line_control
            })
            .bg(if selected {
                tokens.accent_soft
            } else {
                tokens.raised
            })
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _window, cx| {
                    this.choice = card_choice;
                    cx.emit(SettingsDialogEvent::SelectThemeChoice(card_choice));
                    cx.notify();
                }),
            )
            .child(swatches)
            .child(
                div()
                    .text_size(px(theme.sizes.sm))
                    .text_color(if is_active { tokens.accent } else { tokens.ink })
                    .child(t(self.lang, theme_name_key(id))),
            )
    }

    fn render_system_row(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let selected = self.choice == ThemeChoice::System;
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_2()
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(if selected {
                tokens.accent
            } else {
                tokens.line_control
            })
            .bg(if selected {
                tokens.accent_soft
            } else {
                tokens.raised
            })
            .text_size(px(theme.sizes.md))
            .text_color(if selected { tokens.accent } else { tokens.ink })
            .cursor_pointer()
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
            )
    }

    fn render_grid_row(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        div()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_2()
            .rounded(px(theme.radii.md))
            .border_1()
            .border_color(tokens.line_control)
            .bg(tokens.raised)
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _window, cx| {
                    this.show_grid = !this.show_grid;
                    cx.emit(SettingsDialogEvent::ToggleGrid(this.show_grid));
                    cx.notify();
                }),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.md))
                    .text_color(tokens.ink)
                    .child(t(self.lang, "settings.show_grid")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .w(px(theme.layout.control))
                    .h(px(theme.sizes.md))
                    .px(px(theme.radii.xs))
                    .rounded(px(theme.radii.lg))
                    .bg(if self.show_grid {
                        tokens.accent
                    } else {
                        tokens.line_control
                    })
                    .when(self.show_grid, |d| d.justify_end())
                    .when(!self.show_grid, |d| d.justify_start())
                    .child(
                        div()
                            .w(px(theme.sizes.xs))
                            .h(px(theme.sizes.xs))
                            .rounded(px(theme.radii.lg))
                            .bg(tokens.surface),
                    ),
            )
    }

    fn render_language_row(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let lang_button = |_id: &'static str, lang: Language, label_key: &'static str| {
            let selected = self.lang == lang;
            div()
                .flex_1()
                .px_3()
                .py_2()
                .rounded(px(theme.radii.md))
                .border_1()
                .border_color(if selected {
                    tokens.accent
                } else {
                    tokens.line_control
                })
                .bg(if selected {
                    tokens.accent_soft
                } else {
                    tokens.raised
                })
                .text_size(px(theme.sizes.sm))
                .text_color(if selected { tokens.accent } else { tokens.ink })
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _window, cx| {
                        this.lang = lang;
                        cx.emit(SettingsDialogEvent::SelectLanguage(lang));
                        cx.notify();
                    }),
                )
                .child(t(self.lang, label_key))
        };

        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_size(px(theme.sizes.sm))
                    .text_color(tokens.ink2)
                    .child(t(self.lang, "settings.language")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(lang_button("lang-zh", Language::Zh, "settings.language_zh"))
                    .child(lang_button("lang-en", Language::En, "settings.language_en")),
            )
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let cards = div().flex().flex_row().gap_2().children(
            ThemeId::ALL
                .into_iter()
                .map(|id| self.render_theme_card(id, cx)),
        );

        div()
            .flex()
            .flex_col()
            .w(px(theme.layout.left_panel + theme.layout.right_panel))
            .p_3()
            .gap_3()
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.line)
            .rounded(px(theme.radii.lg))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(theme.sizes.lg))
                            .text_color(tokens.ink)
                            .child(t(self.lang, "dialog.settings_title")),
                    )
                    .child(
                        close_button(self.lang, &theme, "dialog.close", "settings-close")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_, _, _window, cx| {
                                    cx.emit(SettingsDialogEvent::Close);
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .text_color(tokens.ink2)
                            .child(t(self.lang, "settings.theme")),
                    )
                    .child(cards)
                    .child(self.render_system_row(cx))
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(t(self.lang, "settings.theme_hint")),
                    ),
            )
            .child(self.render_grid_row(cx))
            .child(self.render_language_row(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .rounded(px(theme.radii.md))
                    .bg(tokens.raised)
                    .child(
                        div()
                            .text_size(px(theme.sizes.md))
                            .text_color(tokens.ink)
                            .child(t(self.lang, "settings.reduce_motion")),
                    )
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(t(self.lang, "settings.reduce_motion_hint")),
                    )
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(if self.reduce_motion {
                                tokens.accent
                            } else {
                                tokens.ink3
                            })
                            .child(if self.reduce_motion { "ON" } else { "OFF" }),
                    ),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "settings.about_body")),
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
}

impl EventEmitter<ShortcutsDialogEvent> for ShortcutsDialog {}

impl ShortcutsDialog {
    pub fn new(lang: Language, _cx: &mut Context<Self>) -> Self {
        Self { lang }
    }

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
            .gap_3()
            .max_h(px(theme.layout.row * 16.))
            .overflow_y_scroll();

        for group in SHORTCUT_GROUPS {
            let mut group_div = div().flex().flex_col().gap_1().child(
                div()
                    .text_size(px(theme.sizes.xs))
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
                        .gap_3()
                        .min_h(px(theme.layout.row))
                        .child(
                            div()
                                .px_2()
                                .py(px(theme.radii.xs))
                                .rounded(px(theme.radii.sm))
                                .bg(tokens.raised)
                                .border_1()
                                .border_color(tokens.line)
                                .font_family(theme.fonts.mono.clone())
                                .text_size(px(theme.sizes.xs))
                                .text_color(tokens.ink)
                                .child(row.keys),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(theme.sizes.sm))
                                .text_color(tokens.ink2)
                                .child(group.label(row, self.lang)),
                        ),
                );
            }
            body = body.child(group_div);
        }

        div()
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width))
            .p_3()
            .gap_3()
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.line)
            .rounded(px(theme.radii.lg))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(ShortcutsDialogEvent::Close);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(theme.sizes.lg))
                            .text_color(tokens.ink)
                            .child(t(self.lang, "shortcuts.title")),
                    )
                    .child(
                        close_button(self.lang, &theme, "dialog.close", "shortcuts-close")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_, _, _window, cx| {
                                    cx.emit(ShortcutsDialogEvent::Close);
                                }),
                            ),
                    ),
            )
            .child(body)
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
}

impl EventEmitter<AboutDialogEvent> for AboutDialog {}

impl AboutDialog {
    pub fn new(lang: Language, _cx: &mut Context<Self>) -> Self {
        Self { lang }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }
}

impl Render for AboutDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        div()
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * 0.75))
            .p_3()
            .gap_3()
            .bg(tokens.surface)
            .border_1()
            .border_color(tokens.line)
            .rounded(px(theme.radii.lg))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    cx.emit(AboutDialogEvent::Close);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(theme.sizes.xl))
                            .text_color(tokens.ink)
                            .child(t(self.lang, "app.title")),
                    )
                    .child(
                        close_button(self.lang, &theme, "dialog.close", "about-close")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|_, _, _window, cx| {
                                    cx.emit(AboutDialogEvent::Close);
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.md))
                    .text_color(tokens.accent)
                    .child(t(self.lang, "app.subtitle")),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.sm))
                    .text_color(tokens.ink2)
                    .child(t(self.lang, "settings.about_body")),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(t(self.lang, "settings.about_version")),
            )
            .child(div().flex().justify_end().child(
                close_button(self.lang, &theme, "dialog.ok", "about-ok").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _window, cx| {
                        cx.emit(AboutDialogEvent::Close);
                    }),
                ),
            ))
    }
}

// ---------------------------------------------------------------------------
// Toast box
// ---------------------------------------------------------------------------

pub fn toast_box(theme: &Theme, toast: &Toast, lang: Language) -> gpui::Div {
    let tokens = &theme.tokens;
    let mut box_div = div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .w(px(theme.layout.left_panel))
        .px_3()
        .py_2()
        .bg(tokens.raised)
        .border_1()
        .border_color(toast_tone_color(tokens, toast.tone))
        .rounded(px(theme.radii.md))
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
                .px_2()
                .py(px(theme.radii.xs))
                .rounded(px(theme.radii.sm))
                .bg(tokens.accent_soft)
                .text_size(px(theme.sizes.xs))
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
