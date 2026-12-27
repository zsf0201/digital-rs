//! Item picker dialog (EDIT-03).
//!
//! Mirrors Java `ItemPicker`: when several elements overlap at the clicked
//! position, a modal list lets the user pick one with the keyboard
//! (`Up`/`Down`/`Enter`/`Esc`) or the mouse (click selects, double-click
//! confirms).

use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, t};
use gpui::{
    ClickEvent, Context, Div, EventEmitter, Focusable, FontWeight, KeyDownEvent, ParentElement,
    Render, Window, div, prelude::*, px,
};

use crate::skin;

/// Selection state of the item picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemPickerState {
    pub title: String,
    pub items: Vec<String>,
    pub selected: usize,
}

impl ItemPickerState {
    pub fn new(title: impl Into<String>, items: Vec<String>) -> Self {
        Self {
            title: title.into(),
            items,
            selected: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Moves the highlight up, wrapping around at the top.
    pub fn move_up(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.selected = if self.selected == 0 {
            self.items.len() - 1
        } else {
            self.selected - 1
        };
    }

    /// Moves the highlight down, wrapping around at the bottom.
    pub fn move_down(&mut self) {
        if self.items.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.items.len();
    }

    /// Selects `index` when in range; returns `true` when it changed.
    pub fn select_index(&mut self, index: usize) -> bool {
        if index < self.items.len() && self.selected != index {
            self.selected = index;
            true
        } else {
            false
        }
    }

    /// Index of the highlighted item, or `None` when the list is empty.
    pub fn pick(&self) -> Option<usize> {
        (!self.items.is_empty()).then_some(self.selected)
    }
}

/// Events emitted by [`ItemPickerDialog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemPickerEvent {
    Close,
    Picked(usize),
}

/// Modal list dialog used to disambiguate overlapping elements.
pub struct ItemPickerDialog {
    lang: Language,
    state: ItemPickerState,
    hovered: Option<usize>,
}

impl EventEmitter<ItemPickerEvent> for ItemPickerDialog {}

impl Focusable for ItemPickerDialog {
    fn focus_handle(&self, cx: &gpui::App) -> gpui::FocusHandle {
        cx.focus_handle()
    }
}

impl ItemPickerDialog {
    pub fn new(
        lang: Language,
        title: impl Into<String>,
        items: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.notify();
        Self {
            lang,
            state: ItemPickerState::new(title, items),
            hovered: None,
        }
    }

    pub fn state(&self) -> &ItemPickerState {
        &self.state
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        cx.notify();
    }

    pub fn move_up(&mut self, cx: &mut Context<Self>) {
        self.state.move_up();
        cx.notify();
    }

    pub fn move_down(&mut self, cx: &mut Context<Self>) {
        self.state.move_down();
        cx.notify();
    }

    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.state.pick() {
            cx.emit(ItemPickerEvent::Picked(index));
        } else {
            cx.emit(ItemPickerEvent::Close);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                cx.stop_propagation();
                cx.emit(ItemPickerEvent::Close);
            }
            "enter" | "return" => {
                cx.stop_propagation();
                self.confirm(cx);
            }
            "up" => {
                cx.stop_propagation();
                self.move_up(cx);
            }
            "down" => {
                cx.stop_propagation();
                self.move_down(cx);
            }
            _ => {}
        }
    }

    fn render_row(
        &self,
        theme: &Theme,
        index: usize,
        label: String,
        cx: &mut Context<Self>,
    ) -> gpui::SpringAnimationElement<gpui::Stateful<Div>> {
        let tokens = &theme.tokens;
        let selected = self.state.selected == index;
        let hovered = self.hovered == Some(index);
        let key = skin::hover_key(&format!("item-picker-{index}"));
        let base_bg = if selected {
            tokens.selection
        } else {
            skin::alpha(tokens.ink, 0.0)
        };
        let hover_bg = if selected {
            skin::mix(tokens.selection, tokens.glass_rim, 0.35)
        } else {
            skin::hover_fill(theme)
        };
        let fg = if selected {
            tokens.selection_ink
        } else {
            tokens.ink
        };
        let el = div()
            .id(("item-picker-row", index))
            .flex()
            .items_center()
            .gap(px(space::S2))
            .h(px(28.))
            .px(px(space::S2))
            .rounded(px(theme.radii.sm))
            .bg(base_bg)
            .text_color(fg)
            .text_size(px(theme.sizes.sm))
            .cursor_pointer()
            .on_hover(cx.listener(move |this: &mut Self, hovered: &bool, _, cx| {
                let next = if *hovered {
                    Some(index)
                } else if this.hovered == Some(index) {
                    None
                } else {
                    this.hovered
                };
                if next != this.hovered {
                    this.hovered = next;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, ev: &ClickEvent, _window, cx| {
                this.state.select_index(index);
                if ev.click_count() >= 2 {
                    this.confirm(cx);
                } else {
                    cx.notify();
                }
            }))
            .child(div().w(px(6.)).h(px(6.)).rounded(px(3.)).bg(if selected {
                tokens.selection_border
            } else {
                skin::alpha(tokens.ink, 0.0)
            }))
            .child(div().flex_1().child(label));
        let el = if selected {
            el.shadow(skin::selection_shadows(theme))
        } else {
            el
        };
        let border = if selected {
            tokens.selection_border
        } else {
            base_bg
        };
        skin::spring_hover(
            skin::press_feedback(el, theme),
            key,
            hovered,
            base_bg,
            hover_bg,
            border,
            border,
            fg,
            fg,
        )
    }
}

impl Render for ItemPickerDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;

        let close = widgets::button(
            &theme,
            "item-picker-close",
            t(self.lang, "dialog.close"),
            ButtonVariant::Ghost,
            ButtonSize::Sm,
            ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(ItemPickerEvent::Close);
        }));

        let mut list = div()
            .id("item-picker-list")
            .flex()
            .flex_col()
            .gap(px(2.))
            .max_h(px(280.))
            .overflow_y_scroll();
        for (index, label) in self.state.items.iter().enumerate() {
            list = list.child(self.render_row(&theme, index, label.clone(), cx));
        }

        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(theme.layout.palette_width * 0.7))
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
                                    .child(self.state.title.clone()),
                            )
                            .child(close),
                    )
                    .child(list)
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .child(t(self.lang, "item_picker.hint")),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_wraps_navigation_and_picks() {
        let mut state = ItemPickerState::new("Pick", vec!["A".into(), "B".into(), "C".into()]);
        assert_eq!(state.pick(), Some(0));
        state.move_up();
        assert_eq!(state.selected, 2);
        state.move_down();
        assert_eq!(state.selected, 0);
        state.move_down();
        assert_eq!(state.selected, 1);
        assert!(state.select_index(2));
        assert!(!state.select_index(2));
        assert!(!state.select_index(9));
        assert_eq!(state.pick(), Some(2));
    }

    #[test]
    fn empty_state_has_no_pick() {
        let mut state = ItemPickerState::new("Pick", Vec::new());
        assert!(state.is_empty());
        state.move_up();
        state.move_down();
        assert_eq!(state.pick(), None);
    }
}
