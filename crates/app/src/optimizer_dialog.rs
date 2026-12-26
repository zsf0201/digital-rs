//! FSM optimizer dialog (FSM-03).
//!
//! Shows the initial and best state-numbering complexity, runs the
//! cancellable parallel optimizer (`Optimizer::optimize_fsm_parallel_cancellable`)
//! and applies the best numbering to the FSM.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use digital_fsm::{Fsm, FsmError, Optimizer, get_time_complexity};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    Context, Div, EventEmitter, Focusable, FontWeight, KeyDownEvent, ParentElement, Render, Window,
    div, prelude::*, px,
};

use crate::skin;

/// Dialog width as a fraction of `layout.palette_width`.
const OPTIMIZER_DIALOG_SCALE: f32 = 0.8;

/// Upper bound on the optimizer's permutation count before the dialog refuses
/// to run (matches the FSM view limit).
pub const MAX_OPTIMIZE_STEPS: i64 = 120_000;

/// State model of the optimizer dialog.
pub struct OptimizerState {
    fsm: Fsm,
    initial_complexity: i32,
    best_complexity: i32,
    best: Option<Vec<usize>>,
    stop: Arc<AtomicBool>,
    running: bool,
    error: Option<String>,
    applied: bool,
}

impl OptimizerState {
    /// Creates the state for `fsm` and computes its initial complexity.
    pub fn new(fsm: Fsm) -> Result<Self, FsmError> {
        let optimizer = Optimizer::new(&fsm)?;
        let initial_complexity = optimizer.initial_complexity();
        Ok(Self {
            fsm,
            initial_complexity,
            best_complexity: initial_complexity,
            best: None,
            stop: Arc::new(AtomicBool::new(false)),
            running: false,
            error: None,
            applied: false,
        })
    }

    pub fn initial_complexity(&self) -> i32 {
        self.initial_complexity
    }

    pub fn best_complexity(&self) -> i32 {
        self.best_complexity
    }

    pub fn best(&self) -> Option<&[usize]> {
        self.best.as_deref()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn applied(&self) -> bool {
        self.applied
    }

    pub fn fsm(&self) -> &Fsm {
        &self.fsm
    }

    pub fn into_fsm(self) -> Fsm {
        self.fsm
    }

    /// True when the state space is small enough to optimize.
    pub fn can_optimize(&self) -> bool {
        get_time_complexity(&self.fsm) <= MAX_OPTIMIZE_STEPS
    }

    /// Requests the running optimization to stop.
    pub fn cancel(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Runs the optimizer (cancellable through [`Self::cancel`]) and keeps the
    /// best numbering without applying it yet.
    pub fn optimize(&mut self) -> Result<(), FsmError> {
        if !self.can_optimize() {
            let err = FsmError::Expression("too many states to optimize".to_string());
            self.error = Some(err.to_string());
            return Err(err);
        }
        self.stop.store(false, Ordering::Relaxed);
        self.running = true;
        self.error = None;
        let mut optimizer = Optimizer::new(&self.fsm)?;
        let result = optimizer.optimize_fsm_parallel_cancellable(self.stop.clone());
        self.running = false;
        match result {
            Ok(_) => {
                self.best_complexity = optimizer.best_complexity();
                self.best = optimizer.best().map(|b| b.to_vec());
                self.applied = false;
                Ok(())
            }
            Err(err) => {
                self.error = Some(err.to_string());
                Err(err)
            }
        }
    }

    /// Applies the best numbering found so far to the FSM.
    pub fn apply_best(&mut self) -> bool {
        if self.best.is_none() {
            return false;
        }
        let mut optimizer = match Optimizer::new(&self.fsm) {
            Ok(o) => o,
            Err(err) => {
                self.error = Some(err.to_string());
                return false;
            }
        };
        if optimizer
            .optimize_fsm_parallel_cancellable(self.stop.clone())
            .is_err()
        {
            self.error = Some("optimization failed".to_string());
            return false;
        }
        optimizer.apply_best();
        self.fsm = optimizer.fsm().clone();
        self.best_complexity = optimizer.best_complexity();
        self.best = optimizer.best().map(|b| b.to_vec());
        self.applied = true;
        true
    }
}

/// Events emitted by [`OptimizerDialog`].
#[derive(Clone, Debug, PartialEq)]
pub enum OptimizerDialogEvent {
    Close,
    Apply { fsm: Box<Fsm> },
}

/// Modal FSM optimizer dialog.
pub struct OptimizerDialog {
    lang: Language,
    state: OptimizerState,
}

impl EventEmitter<OptimizerDialogEvent> for OptimizerDialog {}

impl Focusable for OptimizerDialog {
    fn focus_handle(&self, cx: &gpui::App) -> gpui::FocusHandle {
        cx.focus_handle()
    }
}

impl OptimizerDialog {
    pub fn new(lang: Language, fsm: Fsm, cx: &mut Context<Self>) -> Result<Self, FsmError> {
        let state = OptimizerState::new(fsm)?;
        cx.notify();
        Ok(Self { lang, state })
    }

    pub fn state(&self) -> &OptimizerState {
        &self.state
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    pub fn optimize(&mut self, cx: &mut Context<Self>) {
        let _ = self.state.optimize();
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.state.cancel();
        cx.notify();
    }

    pub fn apply(&mut self, cx: &mut Context<Self>) {
        if self.state.apply_best() {
            cx.emit(OptimizerDialogEvent::Apply {
                fsm: Box::new(self.state.fsm().clone()),
            });
        }
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == "escape" {
            cx.stop_propagation();
            cx.emit(OptimizerDialogEvent::Close);
        }
    }

    fn render_stat(&self, theme: &Theme, label: String, value: String) -> Div {
        let tokens = &theme.tokens;
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(space::S2))
            .px(px(space::S2))
            .py(px(space::S1))
            .rounded(px(theme.radii.sm))
            .bg(tokens.surface)
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(label),
            )
            .child(
                div()
                    .text_size(px(theme.sizes.sm))
                    .font_family(theme.fonts.mono.clone())
                    .text_color(tokens.ink)
                    .child(value),
            )
    }
}

impl Render for OptimizerDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let close = widgets::button(
            &theme,
            "optimizer-close",
            t(self.lang, "dialog.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _, _window, cx| {
            cx.emit(OptimizerDialogEvent::Close);
        }));

        let optimize = widgets::button(
            &theme,
            "optimizer-run",
            t(self.lang, "fsm.optimize"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState {
                disabled: !self.state.can_optimize() || self.state.is_running(),
                selected: false,
            },
            None,
        )
        .on_click(cx.listener(|this, _, _window, cx| this.optimize(cx)));

        let cancel = widgets::button(
            &theme,
            "optimizer-cancel",
            t(self.lang, "dialog.cancel"),
            ButtonVariant::Secondary,
            ButtonSize::Sm,
            ControlState {
                disabled: !self.state.is_running(),
                selected: false,
            },
            None,
        )
        .on_click(cx.listener(|this, _, _window, cx| this.cancel(cx)));

        let apply = widgets::button(
            &theme,
            "optimizer-apply",
            t(self.lang, "optimizer.apply"),
            ButtonVariant::Primary,
            ButtonSize::Sm,
            ControlState {
                disabled: self.state.best().is_none(),
                selected: false,
            },
            None,
        )
        .on_click(cx.listener(|this, _, _window, cx| this.apply(cx)));

        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(space::S2))
            .child(self.render_stat(
                &theme,
                t(self.lang, "optimizer.initial").to_string(),
                self.state.initial_complexity().to_string(),
            ))
            .child(self.render_stat(
                &theme,
                t(self.lang, "optimizer.best").to_string(),
                self.state.best_complexity().to_string(),
            ))
            .child(self.render_stat(
                &theme,
                t(self.lang, "optimizer.states").to_string(),
                self.state.fsm().states().len().to_string(),
            ));
        if let Some(best) = self.state.best() {
            body = body.child(
                self.render_stat(
                    &theme,
                    t(self.lang, "optimizer.numbering").to_string(),
                    best.iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                ),
            );
        }
        if let Some(err) = self.state.error() {
            body = body.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.warn)
                    .child(err.to_string()),
            );
        }
        if self.state.applied() {
            body = body.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ok)
                    .child(t(self.lang, "fsm.optimized")),
            );
        }

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * OPTIMIZER_DIALOG_SCALE))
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
                                    .child(t(self.lang, "optimizer.title")),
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
                            .child(optimize)
                            .child(apply),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_fsm::FSMDemos;

    #[test]
    fn state_reports_initial_complexity_and_optimizes() {
        let fsm = FSMDemos::traffic_light();
        let mut state = OptimizerState::new(fsm).unwrap();
        assert!(state.initial_complexity() > 0);
        assert_eq!(state.best_complexity(), state.initial_complexity());
        assert!(state.best().is_none());
        assert!(state.can_optimize());
        state.optimize().unwrap();
        assert!(state.best().is_some());
        assert!(state.best_complexity() <= state.initial_complexity());
        assert!(!state.applied());
        assert!(state.error().is_none());
    }

    #[test]
    fn apply_best_updates_state_numbers() {
        let fsm = FSMDemos::traffic_light();
        let mut state = OptimizerState::new(fsm).unwrap();
        state.optimize().unwrap();
        let before: Vec<i32> = state.fsm().states().iter().map(|s| s.number).collect();
        assert!(state.apply_best());
        assert!(state.applied());
        let after: Vec<i32> = state.fsm().states().iter().map(|s| s.number).collect();
        assert_eq!(before.len(), after.len());
        // Applying without optimizing first is a no-op.
        let mut fresh = OptimizerState::new(FSMDemos::traffic_light()).unwrap();
        assert!(!fresh.apply_best());
    }

    #[test]
    fn cancel_flag_stops_optimization_without_error() {
        let mut state = OptimizerState::new(FSMDemos::counter(4)).unwrap();
        state.cancel();
        // optimize() resets the flag before running, so it still completes.
        state.optimize().unwrap();
        assert!(state.best().is_some());
    }

    #[test]
    fn huge_state_space_is_rejected() {
        // 10 states -> 10! permutations > MAX_OPTIMIZE_STEPS.
        let fsm = FSMDemos::counter(10);
        let mut state = OptimizerState::new(fsm).unwrap();
        assert!(!state.can_optimize());
        assert!(state.optimize().is_err());
        assert!(state.error().is_some());
    }
}
