//! Help center view controller (GUI-11 / COMP-14 / SUP-12).
//!
//! Wraps the stateless [`digital_ui::views::help`] renderer around the
//! embedded offline help data (`digital_ui::help::help_data`).

use std::rc::Rc;

use digital_ui::help::{self, HelpKind, help_data};
use digital_ui::views::help::{
    self as help_view, CategorySelected, EntrySelected, HelpEntry as ViewHelpEntry, HelpHandlers,
    HelpHit, HelpLabels, HelpProps, HitStep, SearchCleared, SearchFocused, entry_by_id,
    hit_position, next_hit, search_entries,
};
use digital_ui::widgets::{self, space};
use digital_ui::{Language, Theme, format_placeholders, t};
use gpui::{
    ClickEvent, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    IntoElement, KeyDownEvent, ParentElement, Render, Subscription, Window, div, prelude::*, px,
};

use crate::skin;
use crate::text_input::{TextInput, TextInputEvent};

/// Overlay height in `layout.row` units.
const HELP_OVERLAY_ROWS: f32 = 24.0;
/// Maximum number of recently opened entries kept in the sidebar.
const MAX_RECENT: usize = 8;

/// Events emitted by [`HelpView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelpViewEvent {
    /// The help center was closed.
    Close,
}

/// Help center overlay backed by the embedded offline help index.
pub struct HelpView {
    lang: Language,
    entries: Vec<ViewHelpEntry>,
    query: String,
    selected: Option<usize>,
    category: Option<String>,
    recent: Vec<String>,
    search_focused: bool,
    search_input: Entity<TextInput>,
    _search_sub: Subscription,
    focus_handle: FocusHandle,
}

impl EventEmitter<HelpViewEvent> for HelpView {}

impl HelpView {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let entries = map_entries(lang);
        let selected = if entries.is_empty() { None } else { Some(0) };
        let placeholder = t(lang, "help.search");
        let search_input = cx.new(|cx| TextInput::new(placeholder, cx));
        let search_sub = cx.subscribe(
            &search_input,
            |this: &mut Self, _input, event: &TextInputEvent, cx| match event {
                TextInputEvent::Changed(query) => {
                    this.query = query.clone();
                    this.sync_selection();
                    cx.notify();
                }
                TextInputEvent::Submitted(_) => {
                    this.select_first_hit();
                    this.search_focused = false;
                    cx.notify();
                }
            },
        );
        Self {
            lang,
            entries,
            query: String::new(),
            selected,
            category: None,
            recent: Vec::new(),
            search_focused: false,
            search_input,
            _search_sub: search_sub,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        if self.lang == lang {
            return;
        }
        let selected_id = self
            .selected
            .and_then(|index| self.entries.get(index))
            .map(|entry| entry.id.clone());
        self.lang = lang;
        self.entries = map_entries(lang);
        self.selected = selected_id
            .and_then(|id| entry_by_id(&self.entries, &id))
            .or_else(|| (!self.entries.is_empty()).then_some(0));
        self.category = None;
        let placeholder = t(lang, "help.search");
        self.search_input
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        cx.notify();
    }

    pub fn set_query(&mut self, query: String, cx: &mut Context<Self>) {
        self.query = query;
        let text = self.query.clone();
        self.search_input
            .update(cx, |input, cx| input.set_value(&text, cx));
        self.sync_selection();
        cx.notify();
    }

    /// Opens a specific entry (used by F1 / context help) and records it in
    /// the recent list.
    pub fn open_entry(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(index) = resolve_entry_index(&self.entries, id) else {
            return;
        };
        let entry_id = self.entries[index].id.clone();
        self.selected = Some(index);
        self.query.clear();
        self.search_input
            .update(cx, |input, cx| input.set_value("", cx));
        self.category = None;
        push_recent(&mut self.recent, &entry_id, MAX_RECENT);
        cx.notify();
    }

    /// Opens the help entry for an element type (COMP-14). Accepts element
    /// names such as `And`, `D_FF` or `7400`, as well as full entry ids.
    /// Returns `true` when a matching entry was found and selected.
    pub fn open_element(&mut self, name: &str, cx: &mut Context<Self>) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let component_id = format!("component:{trimmed}");
        if resolve_entry_index(&self.entries, &component_id).is_some() {
            self.open_entry(&component_id, cx);
            return true;
        }
        if resolve_entry_index(&self.entries, trimmed).is_some() {
            self.open_entry(trimmed, cx);
            return true;
        }
        false
    }

    fn sync_selection(&mut self) {
        let hits = visible_hits(&self.entries, &self.query, self.category.as_deref());
        if hits.is_empty() {
            self.selected = None;
        } else if !hits.iter().any(|hit| Some(hit.index) == self.selected) {
            self.selected = Some(hits[0].index);
        }
    }

    fn select_first_hit(&mut self) {
        let hits = visible_hits(&self.entries, &self.query, self.category.as_deref());
        if let Some(index) = first_hit_index(&hits) {
            self.selected = Some(index);
        }
    }

    fn step_hit(&mut self, forward: bool) {
        let hits = visible_hits(&self.entries, &self.query, self.category.as_deref());
        let current = hit_position(&hits, self.selected);
        let next = next_hit(hits.len(), current, forward);
        self.selected = next.and_then(|position| hits.get(position).map(|hit| hit.index));
    }

    fn select_entry(&mut self, index: usize) {
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        let id = entry.id.clone();
        self.selected = Some(index);
        self.search_focused = false;
        push_recent(&mut self.recent, &id, MAX_RECENT);
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        if key == "escape" {
            cx.stop_propagation();
            if !self.query.is_empty() {
                self.query.clear();
                self.search_input
                    .update(cx, |input, cx| input.set_content("", window, cx));
                self.sync_selection();
                cx.notify();
            } else {
                cx.emit(HelpViewEvent::Close);
            }
            return;
        }
        if key == "up" || key == "down" {
            cx.stop_propagation();
            self.step_hit(key == "down");
            cx.notify();
            return;
        }
        if (key == "enter" || key == "return") && (self.search_focused || !self.query.is_empty()) {
            cx.stop_propagation();
            self.select_first_hit();
            self.search_focused = false;
            cx.notify();
        }
    }

    fn render_titlebar(&self, theme: &Theme, result_count: usize, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let count = format_placeholders(t(lang, "help.results"), &[&result_count.to_string()]);
        let close = widgets::button(
            theme,
            ElementId::Name("help-view-close".into()),
            t(lang, "view.close"),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(HelpViewEvent::Close);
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
                            .child(t(lang, "help.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .whitespace_nowrap()
                            .child(count),
                    ),
            )
            .child(close)
    }
}

impl Focusable for HelpView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for HelpView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.left_panel + theme.layout.palette_width,
            theme.layout.row * HELP_OVERLAY_ROWS,
        );
        let hits = visible_hits(&self.entries, &self.query, self.category.as_deref());
        let props = HelpProps {
            id: "help-view".to_owned(),
            entries: self.entries.clone(),
            query: self.query.clone(),
            selected: self.selected,
            category: self.category.clone(),
            recent: self.recent.clone(),
            labels: help_labels(self.lang),
        };
        let this = cx.entity();
        let this_select = this.clone();
        let this_search = this.clone();
        let this_clear = this.clone();
        let this_step = this.clone();
        let this_category = this;
        let handlers = HelpHandlers {
            on_select: Some(Rc::new(move |ev: &EntrySelected, _window, cx| {
                let index = ev.index;
                this_select.update(cx, |view, cx| {
                    view.select_entry(index);
                    cx.notify();
                });
            })),
            on_search_focus: Some(Rc::new(move |_: &SearchFocused, window, cx| {
                this_search.update(cx, |view, cx| {
                    view.search_focused = true;
                    let handle = view.search_input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                });
            })),
            on_search_clear: Some(Rc::new(move |_: &SearchCleared, window, cx| {
                this_clear.update(cx, |view, cx| {
                    view.query.clear();
                    view.search_input
                        .update(cx, |input, cx| input.set_content("", window, cx));
                    view.search_focused = true;
                    view.sync_selection();
                    cx.notify();
                });
            })),
            on_hit_step: Some(Rc::new(move |ev: &HitStep, _window, cx| {
                let forward = ev.forward;
                this_step.update(cx, |view, cx| {
                    view.step_hit(forward);
                    cx.notify();
                });
            })),
            on_category: Some(Rc::new(move |ev: &CategorySelected, _window, cx| {
                let category = ev.category.clone();
                this_category.update(cx, |view, cx| {
                    view.category = category;
                    view.sync_selection();
                    cx.notify();
                });
            })),
        };
        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_titlebar(&theme, hits.len(), cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .child(help_view::render_with_search(
                        &theme,
                        &props,
                        handlers,
                        Some(self.search_input.clone().into_any_element()),
                    )),
            )
    }
}

fn help_labels(lang: Language) -> HelpLabels {
    let mut labels = HelpLabels::from_lang(lang);
    labels.title = String::new();
    labels.empty = t(lang, "help.no_results").to_owned();
    labels.search_placeholder = t(lang, "help.search").to_owned();
    labels.all = t(lang, "help.all").to_owned();
    labels.recent = t(lang, "help.recent").to_owned();
    labels.no_selection = t(lang, "help.select_entry").to_owned();
    labels.keywords = String::new();
    labels.aliases = String::new();
    labels
}

fn category_for(entry: &help::HelpEntry, lang: Language) -> String {
    let code = lang.lang_code();
    let category = entry.category(code).trim();
    if !category.is_empty() {
        return category.to_owned();
    }
    match entry.kind {
        HelpKind::Component => t(lang, "help.components"),
        HelpKind::Shortcut => t(lang, "shortcuts.title"),
        HelpKind::TestVector => t(lang, "tests.title"),
        HelpKind::Error => t(lang, "view.error"),
        HelpKind::Cli | HelpKind::Topic => t(lang, "help.categories"),
    }
    .to_owned()
}

fn map_help_entry(entry: &help::HelpEntry, lang: Language) -> ViewHelpEntry {
    let code = lang.lang_code();
    let title = entry.title(code).to_owned();
    let mut body = entry.body(code).to_owned();
    if !entry.pins.is_empty() {
        body.push_str("\n\n## ");
        body.push_str(t(lang, "help.pins"));
        for pin in &entry.pins {
            body.push_str("\n- ");
            body.push_str(&pin.name);
            body.push_str(": ");
            body.push_str(pin.desc(code));
        }
    }
    if !entry.examples.is_empty() {
        body.push_str("\n\n## ");
        body.push_str(t(lang, "help.examples"));
        for example in &entry.examples {
            body.push_str("\n- ");
            body.push_str(example);
        }
    }
    let mut keywords = Vec::new();
    if !entry.name.is_empty() && entry.name != title {
        keywords.push(entry.name.clone());
    }
    ViewHelpEntry {
        id: entry.id.clone(),
        title,
        category: category_for(entry, lang),
        keywords,
        aliases: entry.aliases.clone(),
        body,
    }
}

fn map_entries(lang: Language) -> Vec<ViewHelpEntry> {
    help_data()
        .entries()
        .iter()
        .map(|entry| map_help_entry(entry, lang))
        .collect()
}

fn visible_hits(entries: &[ViewHelpEntry], query: &str, category: Option<&str>) -> Vec<HelpHit> {
    let mut hits = search_entries(entries, query);
    if let Some(category) = category
        && !category.is_empty()
    {
        hits.retain(|hit| {
            entries
                .get(hit.index)
                .is_some_and(|entry| entry.category == category)
        });
    }
    hits
}

fn first_hit_index(hits: &[HelpHit]) -> Option<usize> {
    hits.first().map(|hit| hit.index)
}

fn push_recent(recent: &mut Vec<String>, id: &str, max: usize) {
    recent.retain(|item| item != id);
    recent.insert(0, id.to_owned());
    recent.truncate(max);
}

fn resolve_entry_index(entries: &[ViewHelpEntry], id: &str) -> Option<usize> {
    if let Some(index) = entry_by_id(entries, id) {
        return Some(index);
    }
    let data = help_data();
    let canonical = data
        .entry(id)
        .or_else(|| data.component(id))
        .map(|entry| entry.id.as_str())?;
    entry_by_id(entries, canonical)
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_ui::views::help::recent_indices;

    #[test]
    fn maps_all_entries_and_components() {
        let entries = map_entries(Language::En);
        assert_eq!(entries.len(), help_data().entries().len());
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry.id.starts_with("component:"))
                .count(),
            241
        );
        assert_eq!(help_data().component_count(), 241);
        let add = entries
            .iter()
            .find(|entry| entry.id == "component:Add")
            .expect("Add entry");
        assert_eq!(add.title, "Adder");
        assert_eq!(add.category, "Arithmetic");
        assert!(add.body.contains("Pins"));
        assert!(add.body.contains("Examples"));
        assert!(add.keywords.contains(&"Add".to_owned()));
        assert!(!add.aliases.is_empty());

        let zh = map_entries(Language::Zh);
        let zh_add = zh
            .iter()
            .find(|entry| entry.id == "component:Add")
            .expect("Add entry");
        assert_ne!(zh_add.title, add.title);
        assert_ne!(zh_add.category, add.category);
        assert!(zh_add.body.contains(t(Language::Zh, "help.pins")));
    }

    #[test]
    fn search_hits_and_hit_navigation() {
        let entries = map_entries(Language::En);
        let add_index = entries
            .iter()
            .position(|entry| entry.id == "component:Add")
            .expect("Add index");
        let hits = visible_hits(&entries, "adder", None);
        assert!(!hits.is_empty());
        assert!(hits.iter().any(|hit| hit.index == add_index));
        let position = hit_position(&hits, Some(add_index));
        assert!(position.is_some());
        assert!(next_hit(hits.len(), position, true).is_some());
        assert!(next_hit(hits.len(), position, false).is_some());
        assert_eq!(next_hit(0, None, true), None);
        assert!(visible_hits(&entries, "zzzzzz", None).is_empty());
    }

    #[test]
    fn category_filter_narrows_hits() {
        let entries = map_entries(Language::En);
        let all = visible_hits(&entries, "", None);
        assert_eq!(all.len(), entries.len());
        let arithmetic = visible_hits(&entries, "", Some("Arithmetic"));
        assert!(!arithmetic.is_empty());
        assert!(
            arithmetic
                .iter()
                .all(|hit| entries[hit.index].category == "Arithmetic")
        );
        let combined = visible_hits(&entries, "adder", Some("Arithmetic"));
        assert!(
            combined
                .iter()
                .any(|hit| entries[hit.index].id == "component:Add")
        );
        assert!(visible_hits(&entries, "zzzzzz", Some("Arithmetic")).is_empty());
    }

    #[test]
    fn recent_entries_are_deduped_and_capped() {
        let mut recent = Vec::new();
        push_recent(&mut recent, "a", 3);
        push_recent(&mut recent, "b", 3);
        push_recent(&mut recent, "c", 3);
        assert_eq!(recent, vec!["c", "b", "a"]);
        push_recent(&mut recent, "a", 3);
        assert_eq!(recent, vec!["a", "c", "b"]);
        push_recent(&mut recent, "d", 3);
        assert_eq!(recent, vec!["d", "a", "c"]);

        let entries = map_entries(Language::En);
        let add_index = entries
            .iter()
            .position(|entry| entry.id == "component:Add")
            .expect("Add index");
        let indices = recent_indices(
            &entries,
            &[
                "component:Add".to_owned(),
                "missing".to_owned(),
                "component:Add".to_owned(),
            ],
        );
        assert_eq!(indices, vec![add_index]);
    }

    #[test]
    fn open_entry_resolves_ids_and_component_names() {
        let entries = map_entries(Language::En);
        let add_index = entries
            .iter()
            .position(|entry| entry.id == "component:Add")
            .expect("Add index");
        assert_eq!(
            resolve_entry_index(&entries, "component:Add"),
            Some(add_index)
        );
        assert_eq!(resolve_entry_index(&entries, "Add"), Some(add_index));
        assert_eq!(resolve_entry_index(&entries, "does-not-exist"), None);
    }

    #[test]
    fn element_help_lookup_resolves_component_names() {
        let entries = map_entries(Language::En);
        for name in ["And", "D_FF", "7400", "Add"] {
            let id = format!("component:{name}");
            assert!(
                resolve_entry_index(&entries, &id).is_some(),
                "missing help for {name}"
            );
        }
        assert_eq!(
            resolve_entry_index(&entries, "component:NoSuchElement"),
            None
        );
        assert_eq!(resolve_entry_index(&entries, "   "), None);
    }

    #[test]
    fn kind_categories_cover_uncategorized_entries() {
        let entries = map_entries(Language::En);
        assert!(entries.iter().all(|entry| !entry.category.is_empty()));
        let shortcut = entries
            .iter()
            .find(|entry| entry.id.starts_with("shortcut:s1:"))
            .expect("shortcut entry");
        assert_eq!(shortcut.category, t(Language::En, "shortcuts.title"));
        let error = entries
            .iter()
            .find(|entry| entry.id.starts_with("error:"))
            .expect("error entry");
        assert_eq!(error.category, t(Language::En, "view.error"));
    }

    #[test]
    fn first_hit_index_handles_empty_and_scored_hits() {
        assert_eq!(first_hit_index(&[]), None);
        let entries = map_entries(Language::En);
        let hits = visible_hits(&entries, "adder", None);
        assert_eq!(first_hit_index(&hits), hits.first().map(|hit| hit.index));
        assert!(first_hit_index(&hits).is_some());
        assert_eq!(
            first_hit_index(&visible_hits(&entries, "zzzzzz", None)),
            None
        );
    }
}
