//! Step-by-step tutorial view controller (GUI-08 / GUI-11).
//!
//! Replaces the Java `InitialTutorial` dialog with a manual step list:
//! eleven steps matching the original tutorial (`tutorial1` … `tutorial11`
//! from the migrated 7-language table), short step titles, previous / next /
//! finish navigation, skip and close actions.

use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, format_placeholders, t};
use gpui::{
    App, ClickEvent, Context, Div, EventEmitter, FocusHandle, Focusable, FontWeight, IntoElement,
    KeyDownEvent, ParentElement, Render, Stateful, Window, div, prelude::*, px,
};

use crate::skin;

/// Overlay width as a multiple of `layout.palette_width`.
const TUTORIAL_WIDTH_SCALE: f32 = 1.55;
/// Overlay height in `layout.row` units.
const TUTORIAL_HEIGHT_ROWS: f32 = 20.0;
/// Line height multiplier for tutorial paragraphs.
const BODY_LINE_HEIGHT: f32 = 1.6;
/// Width of the step-number column in `layout.row` units.
const NUMBER_COLUMN_ROWS: f32 = 1.4;

/// One tutorial step: a short title key and the original tutorial body key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TutorialStep {
    pub title_key: &'static str,
    pub body_key: &'static str,
}

/// The eleven steps of the original Digital tutorial.
pub const TUTORIAL_STEPS: [TutorialStep; 11] = [
    TutorialStep {
        title_key: "tutorial.step1",
        body_key: "tutorial1",
    },
    TutorialStep {
        title_key: "tutorial.step2",
        body_key: "tutorial2",
    },
    TutorialStep {
        title_key: "tutorial.step3",
        body_key: "tutorial3",
    },
    TutorialStep {
        title_key: "tutorial.step4",
        body_key: "tutorial4",
    },
    TutorialStep {
        title_key: "tutorial.step5",
        body_key: "tutorial5",
    },
    TutorialStep {
        title_key: "tutorial.step6",
        body_key: "tutorial6",
    },
    TutorialStep {
        title_key: "tutorial.step7",
        body_key: "tutorial7",
    },
    TutorialStep {
        title_key: "tutorial.step8",
        body_key: "tutorial8",
    },
    TutorialStep {
        title_key: "tutorial.step9",
        body_key: "tutorial9",
    },
    TutorialStep {
        title_key: "tutorial.step10",
        body_key: "tutorial10",
    },
    TutorialStep {
        title_key: "tutorial.step11",
        body_key: "tutorial11",
    },
];

/// Events emitted by [`TutorialView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TutorialViewEvent {
    /// The tutorial was closed without finishing.
    Close,
    /// The user chose "skip tutorial" (the shell may persist the preference).
    Skip,
    /// The last step was completed.
    Finished,
}

/// Pure tutorial navigation state (unit-testable without a GPUI context).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TutorialState {
    pub current: usize,
    pub visited: Vec<bool>,
}

impl Default for TutorialState {
    fn default() -> Self {
        let mut visited = vec![false; TUTORIAL_STEPS.len()];
        if let Some(first) = visited.first_mut() {
            *first = true;
        }
        Self {
            current: 0,
            visited,
        }
    }
}

impl TutorialState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_step(&self) -> TutorialStep {
        TUTORIAL_STEPS[self.current.min(TUTORIAL_STEPS.len() - 1)]
    }

    pub fn is_first(&self) -> bool {
        self.current == 0
    }

    pub fn is_last(&self) -> bool {
        self.current + 1 >= TUTORIAL_STEPS.len()
    }

    /// Advances one step; returns `false` when already on the last step.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> bool {
        if self.is_last() {
            return false;
        }
        self.current += 1;
        self.mark_visited();
        true
    }

    /// Goes back one step; returns `false` when already on the first step.
    pub fn prev(&mut self) -> bool {
        if self.current == 0 {
            return false;
        }
        self.current -= 1;
        self.mark_visited();
        true
    }

    /// Jumps to `index` (clamped); returns `true` when the step changed.
    pub fn go_to(&mut self, index: usize) -> bool {
        let next = index.min(TUTORIAL_STEPS.len() - 1);
        if next == self.current {
            self.mark_visited();
            return false;
        }
        self.current = next;
        self.mark_visited();
        true
    }

    fn mark_visited(&mut self) {
        if let Some(flag) = self.visited.get_mut(self.current) {
            *flag = true;
        }
    }
}

/// Step-by-step tutorial overlay.
pub struct TutorialView {
    lang: Language,
    state: TutorialState,
    focus_handle: FocusHandle,
}

impl EventEmitter<TutorialViewEvent> for TutorialView {}

impl Focusable for TutorialView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TutorialView {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        Self {
            lang,
            state: TutorialState::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    /// The tutorial steps (always the eleven original steps).
    pub fn steps(&self) -> &'static [TutorialStep] {
        &TUTORIAL_STEPS
    }

    pub fn state(&self) -> &TutorialState {
        &self.state
    }

    pub fn current_index(&self) -> usize {
        self.state.current
    }

    pub fn current_step(&self) -> TutorialStep {
        self.state.current_step()
    }

    pub fn is_first(&self) -> bool {
        self.state.is_first()
    }

    pub fn is_last(&self) -> bool {
        self.state.is_last()
    }

    pub fn visited(&self) -> &[bool] {
        &self.state.visited
    }

    /// Advances one step; returns `false` when already on the last step.
    pub fn next_inner(&mut self) -> bool {
        self.state.next()
    }

    /// Goes back one step; returns `false` when already on the first step.
    pub fn prev_inner(&mut self) -> bool {
        self.state.prev()
    }

    /// Jumps to `index` (clamped); returns `true` when the step changed.
    pub fn go_to_inner(&mut self, index: usize) -> bool {
        self.state.go_to(index)
    }

    pub fn next(&mut self, cx: &mut Context<Self>) {
        self.state.next();
        cx.notify();
    }

    pub fn prev(&mut self, cx: &mut Context<Self>) {
        self.state.prev();
        cx.notify();
    }

    pub fn go_to(&mut self, index: usize, cx: &mut Context<Self>) {
        self.state.go_to(index);
        cx.notify();
    }

    /// Emits [`TutorialViewEvent::Finished`] (last step completed).
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        cx.emit(TutorialViewEvent::Finished);
    }

    /// Emits [`TutorialViewEvent::Skip`].
    pub fn skip(&mut self, cx: &mut Context<Self>) {
        cx.emit(TutorialViewEvent::Skip);
    }

    /// Emits [`TutorialViewEvent::Close`].
    pub fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(TutorialViewEvent::Close);
    }

    /// Localized step counter (`tutorial.step` with `{0}` / `{1}`).
    pub fn progress_text(&self, lang: Language) -> String {
        let current = (self.state.current + 1).to_string();
        let total = TUTORIAL_STEPS.len().to_string();
        format_placeholders(t(lang, "tutorial.step"), &[&current, &total])
    }

    /// Localized short title of a step.
    pub fn step_title(step: TutorialStep, lang: Language) -> String {
        t(lang, step.title_key).to_string()
    }

    /// Localized body text of a step.
    pub fn step_body(step: TutorialStep, lang: Language) -> String {
        t(lang, step.body_key).to_string()
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        match key {
            "escape" => {
                cx.stop_propagation();
                self.close(cx);
            }
            "left" | "up" => {
                cx.stop_propagation();
                self.prev(cx);
            }
            "right" | "down" => {
                cx.stop_propagation();
                if self.is_last() {
                    self.finish(cx);
                } else {
                    self.next(cx);
                }
            }
            "enter" | "return" => {
                cx.stop_propagation();
                if self.is_last() {
                    self.finish(cx);
                } else {
                    self.next(cx);
                }
            }
            "home" => {
                cx.stop_propagation();
                self.go_to(0, cx);
            }
            "end" => {
                cx.stop_propagation();
                self.go_to(TUTORIAL_STEPS.len() - 1, cx);
            }
            _ => {}
        }
    }

    fn render_header(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let close = widgets::button(
            theme,
            "tutorial-close",
            t(lang, "view.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.close(cx)));
        div()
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
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .child(t(lang, "tutorial")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .whitespace_nowrap()
                            .child(self.progress_text(lang)),
                    ),
            )
            .child(close)
    }

    fn render_sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let mut list = div()
            .id("tutorial-steps")
            .flex()
            .flex_col()
            .gap(px(space::S0))
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .p(px(space::S2));
        for (index, step) in TUTORIAL_STEPS.iter().enumerate() {
            let selected = index == self.state.current;
            let visited = self.state.visited.get(index).copied().unwrap_or(false);
            let number = format!("{}", index + 1);
            let row = div()
                .id(("tutorial-step", index))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .min_h(px(theme.layout.row))
                .px(px(space::S2))
                .rounded(px(theme.radii.sm))
                .bg(if selected {
                    tokens.selection
                } else {
                    skin::alpha(tokens.raised, 0.0)
                })
                .cursor_pointer()
                .hover(|style| {
                    style.bg(if selected {
                        skin::mix(tokens.selection, tokens.glass_rim, 0.35)
                    } else {
                        tokens.hover
                    })
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.go_to(index, cx);
                    window.focus(&this.focus_handle, cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(theme.layout.row * NUMBER_COLUMN_ROWS))
                        .h(px(theme.layout.row * NUMBER_COLUMN_ROWS))
                        .flex_shrink_0()
                        .rounded(px(theme.radii.xl))
                        .bg(if selected {
                            tokens.selection
                        } else if visited {
                            tokens.accent_soft
                        } else {
                            tokens.raised
                        })
                        .border_1()
                        .border_color(if selected {
                            tokens.selection_border
                        } else {
                            skin::alpha(tokens.line, 0.0)
                        })
                        .text_size(px(theme.sizes.xs))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if selected {
                            tokens.selection_ink
                        } else if visited {
                            tokens.accent
                        } else {
                            tokens.ink3
                        })
                        .child(number),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_size(px(theme.sizes.xs))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if selected { tokens.accent } else { tokens.ink })
                        .truncate()
                        .child(Self::step_title(*step, lang)),
                );
            list = list.child(row);
        }
        div()
            .id("tutorial-sidebar")
            .flex()
            .flex_col()
            .w(px(theme.layout.left_panel))
            .flex_shrink_0()
            .min_h(px(0.))
            .border_r_1()
            .border_color(tokens.line)
            .child(
                div()
                    .px(px(space::S3))
                    .pt(px(space::S3))
                    .pb(px(space::S1))
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink3)
                    .child(t(lang, "tutorial.steps")),
            )
            .child(list)
    }

    fn render_detail(&self, theme: &Theme) -> Stateful<Div> {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let step = self.current_step();
        let title = Self::step_title(step, lang);
        let body = Self::step_body(step, lang);
        let mut detail = div()
            .id("tutorial-detail")
            .flex()
            .flex_col()
            .gap(px(space::S3))
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .p(px(space::S5))
            .overflow_y_scroll()
            .child(
                div()
                    .text_size(px(theme.sizes.lg))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tokens.ink)
                    .child(title),
            );
        for paragraph in paragraphs(&body) {
            detail = detail.child(
                div()
                    .text_size(px(theme.sizes.sm))
                    .line_height(gpui::relative(BODY_LINE_HEIGHT))
                    .text_color(tokens.ink2)
                    .child(paragraph),
            );
        }
        detail.child(
            div()
                .mt_auto()
                .pt(px(space::S3))
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(t(lang, "tutorial.hint")),
        )
    }

    fn render_footer(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let skip = widgets::button(
            theme,
            "tutorial-skip",
            t(lang, "tutorialNotNeeded"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.skip(cx)));
        let prev = widgets::button(
            theme,
            "tutorial-prev",
            t(lang, "help.prev"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState::new().with_disabled(self.is_first()),
            None,
        );
        let prev = if self.is_first() {
            prev
        } else {
            prev.on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.prev(cx)))
        };
        let next_label = if self.is_last() {
            t(lang, "tutorial.finish")
        } else {
            t(lang, "help.next")
        };
        let next = widgets::button(
            theme,
            "tutorial-next",
            next_label,
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
            if this.is_last() {
                this.finish(cx);
            } else {
                this.next(cx);
            }
        }));
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::S3))
            .h(px(theme.layout.toolbar))
            .px(px(space::S3))
            .bg(tokens.surface)
            .border_t_1()
            .border_color(tokens.line)
            .child(skip)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(prev)
                    .child(next),
            )
    }
}

impl Render for TutorialView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * TUTORIAL_WIDTH_SCALE,
            theme.layout.row * TUTORIAL_HEIGHT_ROWS,
        );
        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_header(&theme, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_sidebar(&theme, cx))
                    .child(self.render_detail(&theme)),
            )
            .child(self.render_footer(&theme, cx))
    }
}

/// Splits a tutorial body into paragraphs, collapsing single line breaks and
/// indentation from the original `lang_*.xml` strings.
pub fn paragraphs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !current.is_empty() {
                out.push(current.join(" "));
                current.clear();
            }
        } else {
            current.push(trimmed);
        }
    }
    if !current.is_empty() {
        out.push(current.join(" "));
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_cover_the_original_tutorial() {
        assert_eq!(TUTORIAL_STEPS.len(), 11);
        for (index, step) in TUTORIAL_STEPS.iter().enumerate() {
            assert_eq!(step.body_key, format!("tutorial{}", index + 1));
            assert_eq!(step.title_key, format!("tutorial.step{}", index + 1));
        }
    }

    #[test]
    fn existing_tutorial_keys_resolve_from_language_table() {
        assert_eq!(t(Language::En, "tutorial"), "Tutorial");
        assert_eq!(t(Language::Zh, "tutorial"), "使用指南");
        assert!(!t(Language::En, "tutorial1").is_empty());
        assert_ne!(t(Language::En, "tutorial1"), "tutorial1");
        assert_ne!(t(Language::Zh, "tutorial11"), "tutorial11");
        assert_eq!(t(Language::En, "tutorialNotNeeded").trim(), "Skip Tutorial");
    }

    #[test]
    fn navigation_clamps_and_tracks_visited() {
        let mut state = TutorialState::new();
        assert!(state.is_first());
        assert!(!state.is_last());
        assert!(state.visited[0]);
        assert!(!state.prev());
        assert!(state.next());
        assert_eq!(state.current, 1);
        assert!(state.visited[1]);
        assert!(state.prev());
        assert_eq!(state.current, 0);
        assert!(state.go_to(99));
        assert_eq!(state.current, TUTORIAL_STEPS.len() - 1);
        assert!(state.is_last());
        assert!(!state.next());
        assert!(!state.go_to(99));
        assert!(state.go_to(4));
        assert_eq!(state.current, 4);
        assert!(state.visited[4]);
        assert_eq!(state.current_step(), TUTORIAL_STEPS[4]);
    }

    #[test]
    fn progress_text_formats_step_counter() {
        let mut state = TutorialState::new();
        state.go_to(2);
        let current = (state.current + 1).to_string();
        let total = TUTORIAL_STEPS.len().to_string();
        let en_lang = Language::En;
        let zh_lang = Language::Zh;
        let en = format_placeholders(t(en_lang, "tutorial.step"), &[&current, &total]);
        assert!(!en.is_empty());
        if t(en_lang, "tutorial.step").contains("{0}") {
            assert!(en.contains('3'));
            assert!(en.contains("11"));
        }
        let zh = format_placeholders(t(zh_lang, "tutorial.step"), &[&current, &total]);
        assert!(!zh.is_empty());
        if t(zh_lang, "tutorial.step").contains("{0}") {
            assert!(zh.contains('3'));
            assert!(zh.contains("11"));
        }
        assert_eq!(
            format_placeholders("Step {0} of {1}", &[&current, &total]),
            "Step 3 of 11"
        );
    }

    #[test]
    fn paragraphs_split_blank_lines_and_collapse_indentation() {
        let text = "\n  First line\n  continues here.\n\nSecond paragraph.\n";
        assert_eq!(
            paragraphs(text),
            vec![
                "First line continues here.".to_string(),
                "Second paragraph.".to_string(),
            ]
        );
        assert!(paragraphs("  \n\n ").is_empty());
        assert_eq!(paragraphs("single"), vec!["single".to_string()]);
    }

    #[test]
    fn step_titles_and_bodies_use_i18n_keys() {
        let step = TUTORIAL_STEPS[0];
        let en = Language::En;
        assert_eq!(TutorialView::step_title(step, en), t(en, "tutorial.step1"));
        assert_eq!(TutorialView::step_body(step, en), t(en, "tutorial1"));
    }
}
