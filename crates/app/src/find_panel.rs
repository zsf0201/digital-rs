//! In-circuit find/replace (EDIT-12) and the find/replace panel controller.
//!
//! The pure logic ([`FindState`], [`find_matches`], [`replace_label_text`])
//! searches elements by label, element type or attributes, navigates matches
//! with wrap-around and replaces labels (whole label or substring, optionally
//! case-sensitive). [`FindPanel`] wraps that state in a GPUI view controller
//! with two [`TextInput`] fields and emits [`FindPanelEvent`] intents for the
//! shell, which owns the document and canvas.

use digital_core::attrs::{AttrValue, Attrs};
use digital_formats::{CircuitData, DigElement};
use digital_ui::widgets::{self, ButtonSize, ButtonVariant, ControlState, space};
use digital_ui::{Language, Theme, format_placeholders, t};
use gpui::{
    App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    Render, Subscription, Window, div, prelude::*, px,
};

use crate::document::SchematicDocument;
use crate::skin;
use crate::text_input::{TextInput, TextInputEvent};

/// Panel width as a multiple of `layout.palette_width`.
const FIND_WIDTH_SCALE: f32 = 2.2;

/// Which element fields a query is matched against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FindScope {
    /// Label, element type and attributes.
    #[default]
    Any,
    /// `Label` attribute only.
    Label,
    /// `<elementName>` (e.g. `And`, `Tunnel`, `D_FF`).
    ElementType,
    /// Any attribute key or value (including `Label`, `Description`,
    /// `NetName`, `PinNumber`, …).
    Attributes,
}

impl FindScope {
    pub const ALL: [FindScope; 4] = [
        FindScope::Any,
        FindScope::Label,
        FindScope::ElementType,
        FindScope::Attributes,
    ];

    /// i18n key of the scope label.
    pub fn label_key(self) -> &'static str {
        match self {
            FindScope::Any => "find.scope.any",
            FindScope::Label => "find.scope.label",
            FindScope::ElementType => "find.scope.type",
            FindScope::Attributes => "find.scope.attributes",
        }
    }

    /// Cycles to the next scope (for the panel's scope button).
    pub fn next(self) -> Self {
        match self {
            FindScope::Any => FindScope::Label,
            FindScope::Label => FindScope::ElementType,
            FindScope::ElementType => FindScope::Attributes,
            FindScope::Attributes => FindScope::Any,
        }
    }
}

/// Search options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub scope: FindScope,
}

impl Default for FindOptions {
    fn default() -> Self {
        Self {
            case_sensitive: false,
            scope: FindScope::Any,
        }
    }
}

/// How [`FindState::replace_current`] / [`FindState::replace_all`] rewrite a
/// label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplaceMode {
    /// Replace the whole label with the replacement text.
    #[default]
    WholeLabel,
    /// Replace every occurrence of the query inside the label.
    Substring,
}

impl ReplaceMode {
    pub fn next(self) -> Self {
        match self {
            ReplaceMode::WholeLabel => ReplaceMode::Substring,
            ReplaceMode::Substring => ReplaceMode::WholeLabel,
        }
    }
}

/// One matching element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindMatch {
    /// Index into `CircuitData::elements`.
    pub element_index: usize,
    pub element_name: String,
    pub label: String,
    pub pos: (i64, i64),
}

/// Result of replacing one label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplaceResult {
    pub element_index: usize,
    pub old_label: String,
    pub new_label: String,
}

/// Pure find/replace state machine (no GPUI dependency).
#[derive(Clone, Debug, Default)]
pub struct FindState {
    query: String,
    replacement: String,
    options: FindOptions,
    replace_mode: ReplaceMode,
    matches: Vec<FindMatch>,
    current: Option<usize>,
}

impl FindState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn replacement(&self) -> &str {
        &self.replacement
    }

    pub fn options(&self) -> FindOptions {
        self.options
    }

    pub fn case_sensitive(&self) -> bool {
        self.options.case_sensitive
    }

    pub fn scope(&self) -> FindScope {
        self.options.scope
    }

    pub fn replace_mode(&self) -> ReplaceMode {
        self.replace_mode
    }

    pub fn matches(&self) -> &[FindMatch] {
        &self.matches
    }

    pub fn match_count(&self) -> usize {
        self.matches.len()
    }

    /// Index into [`Self::matches`] of the current match.
    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn current_match(&self) -> Option<&FindMatch> {
        self.current.and_then(|index| self.matches.get(index))
    }

    /// Updates the query; returns `true` when it changed (stale matches are
    /// cleared until the next [`Self::search`]).
    pub fn set_query(&mut self, query: impl Into<String>) -> bool {
        let query = query.into();
        if self.query == query {
            return false;
        }
        self.query = query;
        self.matches.clear();
        self.current = None;
        true
    }

    pub fn set_replacement(&mut self, replacement: impl Into<String>) {
        self.replacement = replacement.into();
    }

    /// Updates case sensitivity; returns `true` when it changed.
    pub fn set_case_sensitive(&mut self, case_sensitive: bool) -> bool {
        if self.options.case_sensitive == case_sensitive {
            return false;
        }
        self.options.case_sensitive = case_sensitive;
        self.matches.clear();
        self.current = None;
        true
    }

    /// Updates the search scope; returns `true` when it changed.
    pub fn set_scope(&mut self, scope: FindScope) -> bool {
        if self.options.scope == scope {
            return false;
        }
        self.options.scope = scope;
        self.matches.clear();
        self.current = None;
        true
    }

    pub fn set_replace_mode(&mut self, mode: ReplaceMode) {
        self.replace_mode = mode;
    }

    /// Recomputes matches for `circuit`. Keeps the current match when its
    /// element still matches, otherwise selects the first match.
    pub fn search(&mut self, circuit: &CircuitData) -> &[FindMatch] {
        let previous_element = self.current_match().map(|m| m.element_index);
        self.matches = find_matches(circuit, &self.query, self.options);
        self.current = if self.matches.is_empty() {
            None
        } else if let Some(element) = previous_element {
            self.matches
                .iter()
                .position(|m| m.element_index == element)
                .or(Some(0))
        } else {
            Some(0)
        };
        &self.matches
    }

    /// Advances to the next match, wrapping around.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&FindMatch> {
        if self.matches.is_empty() {
            self.current = None;
            return None;
        }
        let next = match self.current {
            Some(index) => (index + 1) % self.matches.len(),
            None => 0,
        };
        self.current = Some(next);
        self.matches.get(next)
    }

    /// Moves to the previous match, wrapping around.
    pub fn prev(&mut self) -> Option<&FindMatch> {
        if self.matches.is_empty() {
            self.current = None;
            return None;
        }
        let prev = match self.current {
            Some(index) => (index + self.matches.len() - 1) % self.matches.len(),
            None => self.matches.len() - 1,
        };
        self.current = Some(prev);
        self.matches.get(prev)
    }

    /// Selects match `index` (no-op when out of range).
    pub fn select(&mut self, index: usize) -> Option<&FindMatch> {
        if index < self.matches.len() {
            self.current = Some(index);
            self.matches.get(index)
        } else {
            None
        }
    }

    pub fn clear_results(&mut self) {
        self.matches.clear();
        self.current = None;
    }

    /// Clears query, replacement and results (keeps options and mode).
    pub fn clear(&mut self) {
        self.query.clear();
        self.replacement.clear();
        self.matches.clear();
        self.current = None;
    }

    /// Replaces the current match's label and advances to the next match.
    ///
    /// Returns `Ok(None)` when there is no current match or the label would
    /// not change, and `Err` when the document rejects the edit (e.g. a
    /// locked circuit).
    pub fn replace_current(
        &mut self,
        doc: &mut SchematicDocument,
    ) -> Result<Option<ReplaceResult>, String> {
        let Some(current) = self.current_match().cloned() else {
            return Ok(None);
        };
        let old_label = doc
            .circuit()
            .elements
            .get(current.element_index)
            .map(|element| element.attributes.label())
            .unwrap_or_else(|| current.label.clone());
        let new_label = match self.replace_mode {
            ReplaceMode::WholeLabel => self.replacement.clone(),
            ReplaceMode::Substring => match replace_label_text(
                &old_label,
                &self.query,
                &self.replacement,
                self.options.case_sensitive,
            ) {
                Some(label) => label,
                None => return Ok(None),
            },
        };
        if new_label == old_label {
            return Ok(None);
        }
        doc.set_element_label(current.element_index, &new_label)?;
        let old_pos = self.current.unwrap_or(0);
        let old_element = current.element_index;
        self.search(doc.circuit());
        if !self.matches.is_empty() {
            if let Some(pos) = self
                .matches
                .iter()
                .position(|m| m.element_index == old_element)
            {
                self.current = Some((pos + 1) % self.matches.len());
            } else {
                self.current = Some(old_pos % self.matches.len());
            }
        } else {
            self.current = None;
        }
        Ok(Some(ReplaceResult {
            element_index: old_element,
            old_label,
            new_label,
        }))
    }

    /// Replaces the labels of all matches whose label contains the query.
    /// Returns the number of labels changed.
    pub fn replace_all(&mut self, doc: &mut SchematicDocument) -> Result<usize, String> {
        if self.query.is_empty() {
            return Ok(0);
        }
        let targets: Vec<(usize, String)> = self
            .matches
            .iter()
            .filter_map(|m| {
                let old_label = doc
                    .circuit()
                    .elements
                    .get(m.element_index)?
                    .attributes
                    .label();
                if !label_contains(&old_label, &self.query, self.options.case_sensitive) {
                    return None;
                }
                let new_label = match self.replace_mode {
                    ReplaceMode::WholeLabel => self.replacement.clone(),
                    ReplaceMode::Substring => replace_label_text(
                        &old_label,
                        &self.query,
                        &self.replacement,
                        self.options.case_sensitive,
                    )?,
                };
                (new_label != old_label).then_some((m.element_index, new_label))
            })
            .collect();
        let mut changed = 0usize;
        for (index, new_label) in &targets {
            doc.set_element_label(*index, new_label)?;
            changed += 1;
        }
        if changed > 0 {
            self.search(doc.circuit());
        }
        Ok(changed)
    }
}

/// Finds all elements in `circuit` matching `query` in element order.
pub fn find_matches(circuit: &CircuitData, query: &str, options: FindOptions) -> Vec<FindMatch> {
    if query.is_empty() {
        return Vec::new();
    }
    let matcher = Matcher::new(query, options.case_sensitive);
    circuit
        .elements
        .iter()
        .enumerate()
        .filter(|(_, element)| element_matches_with(element, &matcher, options.scope))
        .map(|(index, element)| FindMatch {
            element_index: index,
            element_name: element.element_name.clone(),
            label: element.attributes.label(),
            pos: element.pos,
        })
        .collect()
}

/// Returns true when `element` matches `query` under `options`.
pub fn element_matches(element: &DigElement, query: &str, options: FindOptions) -> bool {
    if query.is_empty() {
        return false;
    }
    let matcher = Matcher::new(query, options.case_sensitive);
    element_matches_with(element, &matcher, options.scope)
}

fn element_matches_with(element: &DigElement, matcher: &Matcher<'_>, scope: FindScope) -> bool {
    match scope {
        FindScope::Label => matcher.matches(&element.attributes.label()),
        FindScope::ElementType => matcher.matches(&element.element_name),
        FindScope::Attributes => attributes_match(&element.attributes, matcher),
        FindScope::Any => {
            matcher.matches(&element.attributes.label())
                || matcher.matches(&element.element_name)
                || attributes_match(&element.attributes, matcher)
        }
    }
}

fn attributes_match(attrs: &Attrs, matcher: &Matcher<'_>) -> bool {
    attrs
        .iter()
        .any(|(key, value)| matcher.matches(key) || attr_value_matches(value, matcher))
}

fn attr_value_matches(value: &AttrValue, matcher: &Matcher<'_>) -> bool {
    match value {
        AttrValue::Text(text) => matcher.matches(text),
        AttrValue::Tagged {
            attrs,
            children,
            text,
            ..
        } => {
            matcher.matches(text)
                || attrs
                    .iter()
                    .any(|(key, value)| matcher.matches(key) || matcher.matches(value))
                || children
                    .iter()
                    .any(|child| attr_value_matches(child, matcher))
        }
    }
}

struct Matcher<'a> {
    raw: &'a str,
    lower: String,
    case_sensitive: bool,
}

impl<'a> Matcher<'a> {
    fn new(query: &'a str, case_sensitive: bool) -> Self {
        Self {
            raw: query,
            lower: if case_sensitive {
                String::new()
            } else {
                query.to_lowercase()
            },
            case_sensitive,
        }
    }

    fn matches(&self, haystack: &str) -> bool {
        if self.case_sensitive {
            haystack.contains(self.raw)
        } else {
            haystack.to_lowercase().contains(&self.lower)
        }
    }
}

/// Returns true when `label` contains `query` under the case rule.
pub fn label_contains(label: &str, query: &str, case_sensitive: bool) -> bool {
    if query.is_empty() {
        return false;
    }
    Matcher::new(query, case_sensitive).matches(label)
}

/// Replaces every occurrence of `query` in `label` with `replacement`.
/// Returns `None` when nothing changed (or `query` is empty).
pub fn replace_label_text(
    label: &str,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
) -> Option<String> {
    if query.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(label.len());
    let mut cursor = 0usize;
    let mut changed = false;
    while cursor <= label.len() {
        let Some((start, end)) = find_next_match(&label[cursor..], query, case_sensitive) else {
            out.push_str(&label[cursor..]);
            break;
        };
        let abs_start = cursor + start;
        let abs_end = cursor + end;
        out.push_str(&label[cursor..abs_start]);
        out.push_str(replacement);
        changed = true;
        if abs_end <= cursor {
            break;
        }
        cursor = abs_end;
    }
    changed.then_some(out)
}

fn find_next_match(haystack: &str, needle: &str, case_sensitive: bool) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    if case_sensitive {
        return haystack
            .find(needle)
            .map(|start| (start, start + needle.len()));
    }
    let needle_lower = needle.to_lowercase();
    let (haystack_lower, map) = lowercase_with_map(haystack);
    let mut search_from = 0usize;
    loop {
        let start = haystack_lower[search_from..].find(&needle_lower)? + search_from;
        let end = start + needle_lower.len();
        let orig_start = *map.get(start)?;
        let orig_end = map.get(end).copied().unwrap_or(haystack.len());
        if orig_end > orig_start {
            return Some((orig_start, orig_end));
        }
        let step = haystack_lower[start..].chars().next()?.len_utf8();
        search_from = start + step;
        if search_from >= haystack_lower.len() {
            return None;
        }
    }
}

fn lowercase_with_map(s: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(s.len());
    let mut map = Vec::with_capacity(s.len() + 1);
    for (orig_idx, ch) in s.char_indices() {
        for lower in ch.to_lowercase() {
            out.push(lower);
            for _ in 0..lower.len_utf8() {
                map.push(orig_idx);
            }
        }
    }
    map.push(s.len());
    (out, map)
}

/// Events emitted by [`FindPanel`] for the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindPanelEvent {
    /// The query or options changed; the shell should call
    /// [`FindPanel::search`] with the current circuit.
    SearchRequested { center: bool },
    /// Matches or the current match changed. `matches` are element indices;
    /// `current` is the current element index; `center` asks the shell to
    /// center the canvas on the current match.
    ResultsChanged {
        matches: Vec<usize>,
        current: Option<usize>,
        center: bool,
    },
    /// The current match's label was replaced; the shell should refresh the
    /// scene/canvas.
    Replaced { element: usize, label: String },
    /// `Replace All` changed `count` labels.
    ReplacedAll { count: usize },
    /// The user asked to replace the current match.
    ReplaceCurrentRequested,
    /// The user asked to replace all matching labels.
    ReplaceAllRequested,
    /// The panel should be closed.
    Close,
    /// Localized message for the shell toast.
    Toast(String),
}

/// Find/replace panel view controller.
pub struct FindPanel {
    lang: Language,
    state: FindState,
    find_input: Entity<TextInput>,
    replace_input: Entity<TextInput>,
    focus_handle: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<FindPanelEvent> for FindPanel {}

impl Focusable for FindPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl FindPanel {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let find_input = cx.new(|cx| TextInput::new(t(lang, "find.placeholder"), cx));
        let replace_input = cx.new(|cx| TextInput::new(t(lang, "find.replace_placeholder"), cx));
        let subs = vec![
            cx.subscribe(
                &find_input,
                |this: &mut Self, _input, ev: &TextInputEvent, cx| match ev {
                    TextInputEvent::Changed(text) => {
                        if this.state.set_query(text.clone()) {
                            cx.emit(FindPanelEvent::SearchRequested { center: true });
                            cx.notify();
                        }
                    }
                    TextInputEvent::Submitted(_) => {
                        if this.state.matches().is_empty() {
                            cx.emit(FindPanelEvent::SearchRequested { center: true });
                        } else {
                            this.next(cx);
                        }
                    }
                },
            ),
            cx.subscribe(
                &replace_input,
                |this: &mut Self, _input, ev: &TextInputEvent, cx| match ev {
                    TextInputEvent::Changed(text) => {
                        this.state.set_replacement(text.clone());
                        cx.notify();
                    }
                    TextInputEvent::Submitted(_) => {
                        cx.emit(FindPanelEvent::ReplaceCurrentRequested);
                    }
                },
            ),
        ];
        Self {
            lang,
            state: FindState::new(),
            find_input,
            replace_input,
            focus_handle: cx.focus_handle(),
            _subs: subs,
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        self.find_input.update(cx, |input, cx| {
            input.set_placeholder(t(lang, "find.placeholder"), cx)
        });
        self.replace_input.update(cx, |input, cx| {
            input.set_placeholder(t(lang, "find.replace_placeholder"), cx)
        });
        cx.notify();
    }

    pub fn state(&self) -> &FindState {
        &self.state
    }

    pub fn query(&self) -> &str {
        self.state.query()
    }

    pub fn matches(&self) -> &[FindMatch] {
        self.state.matches()
    }

    pub fn current_match(&self) -> Option<&FindMatch> {
        self.state.current_match()
    }

    /// Programmatically sets the find query (e.g. prefilled from the selected
    /// element) and requests a new search.
    pub fn set_query(&mut self, query: &str, cx: &mut Context<Self>) {
        if self.state.set_query(query) {
            self.find_input
                .update(cx, |input, cx| input.set_value(query, cx));
            cx.emit(FindPanelEvent::SearchRequested { center: true });
            cx.notify();
        }
    }

    /// Programmatically sets the replacement text.
    pub fn set_replacement(&mut self, replacement: &str, cx: &mut Context<Self>) {
        self.state.set_replacement(replacement);
        self.replace_input
            .update(cx, |input, cx| input.set_value(replacement, cx));
        cx.notify();
    }

    /// Recomputes matches against `circuit` and emits [`FindPanelEvent::ResultsChanged`].
    pub fn search(&mut self, circuit: &CircuitData, center: bool, cx: &mut Context<Self>) {
        self.state.search(circuit);
        self.emit_results(center, cx);
        cx.notify();
    }

    /// Advances to the next match and emits the new results.
    pub fn next(&mut self, cx: &mut Context<Self>) {
        if self.state.next().is_some() {
            self.emit_results(true, cx);
            cx.notify();
        }
    }

    /// Moves to the previous match and emits the new results.
    pub fn prev(&mut self, cx: &mut Context<Self>) {
        if self.state.prev().is_some() {
            self.emit_results(true, cx);
            cx.notify();
        }
    }

    pub fn toggle_case_sensitive(&mut self, cx: &mut Context<Self>) {
        let next = !self.state.case_sensitive();
        self.state.set_case_sensitive(next);
        cx.emit(FindPanelEvent::SearchRequested { center: true });
        cx.notify();
    }

    pub fn cycle_scope(&mut self, cx: &mut Context<Self>) {
        let next = self.state.scope().next();
        self.state.set_scope(next);
        cx.emit(FindPanelEvent::SearchRequested { center: true });
        cx.notify();
    }

    pub fn toggle_replace_mode(&mut self, cx: &mut Context<Self>) {
        let next = self.state.replace_mode().next();
        self.state.set_replace_mode(next);
        cx.notify();
    }

    /// Clears the query, replacement and results.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.state.clear();
        self.find_input
            .update(cx, |input, cx| input.set_value("", cx));
        self.replace_input
            .update(cx, |input, cx| input.set_value("", cx));
        self.emit_results(false, cx);
        cx.notify();
    }

    /// Replaces the current match's label in `doc` and emits the resulting
    /// events (`Replaced`, `ResultsChanged`, or `Toast` on failure).
    pub fn replace_current(&mut self, doc: &mut SchematicDocument, cx: &mut Context<Self>) {
        match self.state.replace_current(doc) {
            Ok(Some(result)) => {
                cx.emit(FindPanelEvent::Replaced {
                    element: result.element_index,
                    label: result.new_label.clone(),
                });
                self.emit_results(true, cx);
                cx.notify();
            }
            Ok(None) => {
                cx.emit(FindPanelEvent::Toast(
                    t(self.lang, "find.no_match").to_owned(),
                ));
            }
            Err(err) => self.emit_error(err, cx),
        }
    }

    /// Replaces all matching labels in `doc` and emits the resulting events.
    pub fn replace_all(&mut self, doc: &mut SchematicDocument, cx: &mut Context<Self>) {
        match self.state.replace_all(doc) {
            Ok(0) => {
                cx.emit(FindPanelEvent::Toast(
                    t(self.lang, "find.no_match").to_owned(),
                ));
            }
            Ok(count) => {
                cx.emit(FindPanelEvent::ReplacedAll { count });
                self.emit_results(true, cx);
                cx.notify();
            }
            Err(err) => self.emit_error(err, cx),
        }
    }

    pub fn focus_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.find_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    pub fn focus_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.replace_input.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    pub fn is_find_focused(&self, window: &Window, cx: &App) -> bool {
        self.find_input.read(cx).is_focused(window)
    }

    pub fn is_replace_focused(&self, window: &Window, cx: &App) -> bool {
        self.replace_input.read(cx).is_focused(window)
    }

    /// True while either panel text field owns keyboard focus.
    pub fn is_input_focused(&self, window: &Window, cx: &App) -> bool {
        self.is_find_focused(window, cx) || self.is_replace_focused(window, cx)
    }

    fn emit_results(&self, center: bool, cx: &mut Context<Self>) {
        let matches = self
            .state
            .matches()
            .iter()
            .map(|m| m.element_index)
            .collect();
        let current = self.state.current_match().map(|m| m.element_index);
        cx.emit(FindPanelEvent::ResultsChanged {
            matches,
            current,
            center,
        });
    }

    fn emit_error(&self, err: String, cx: &mut Context<Self>) {
        let message = if err == crate::document::LOCKED_ERROR {
            t(self.lang, "toast.locked").to_owned()
        } else {
            err
        };
        cx.emit(FindPanelEvent::Toast(message));
    }
}

fn panel_button(
    theme: &Theme,
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    variant: ButtonVariant,
    state: ControlState,
    cx: &mut Context<FindPanel>,
    action: impl Fn(&mut FindPanel, &mut Context<FindPanel>) + 'static,
) -> gpui::Stateful<Div> {
    widgets::button(theme, id, label, variant, ButtonSize::Sm, state, None)
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| action(this, cx)))
}

impl Render for FindPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tokens = &theme.tokens;
        let lang = self.lang;
        let (overlay_w, _) = skin::fit_overlay_size(
            window,
            theme.layout.palette_width * FIND_WIDTH_SCALE,
            theme.layout.row * 4.0,
        );
        let matches_empty = self.state.matches().is_empty();
        let has_query = !self.state.query().is_empty();
        let current = self.state.current_match().cloned();
        let count_text = if !has_query {
            String::new()
        } else if matches_empty {
            t(lang, "find.no_match").to_owned()
        } else {
            let pos = self.state.current_index().map(|i| i + 1).unwrap_or(0);
            let total = self.state.matches().len();
            format_placeholders(
                t(lang, "find.count"),
                &[&pos.to_string(), &total.to_string()],
            )
        };
        let count_color = if has_query && matches_empty {
            tokens.warn
        } else {
            tokens.ink3
        };
        let case_variant = if self.state.case_sensitive() {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Secondary
        };
        let scope = self.state.scope();
        let mode_label = match self.state.replace_mode() {
            ReplaceMode::WholeLabel => t(lang, "find.mode.whole"),
            ReplaceMode::Substring => t(lang, "find.mode.substring"),
        };

        let find_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .child(div().flex_1().min_w(px(0.)).child(self.find_input.clone()))
            .child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(count_color)
                    .whitespace_nowrap()
                    .child(count_text),
            )
            .child(
                widgets::icon_button_glyph(
                    &theme,
                    "find-prev",
                    "\u{2191}",
                    ButtonVariant::Ghost,
                    ButtonSize::Sm,
                    ControlState::new().with_disabled(matches_empty),
                    None,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.prev(cx))),
            )
            .child(
                widgets::icon_button_glyph(
                    &theme,
                    "find-next",
                    "\u{2193}",
                    ButtonVariant::Ghost,
                    ButtonSize::Sm,
                    ControlState::new().with_disabled(matches_empty),
                    None,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.next(cx))),
            )
            .child(panel_button(
                &theme,
                "find-case",
                t(lang, "find.case_sensitive"),
                case_variant,
                ControlState::new().with_selected(self.state.case_sensitive()),
                cx,
                |view, cx| view.toggle_case_sensitive(cx),
            ))
            .child(panel_button(
                &theme,
                "find-scope",
                t(lang, scope.label_key()),
                ButtonVariant::Secondary,
                ControlState::new(),
                cx,
                |view, cx| view.cycle_scope(cx),
            ))
            .child(
                widgets::icon_button_glyph(
                    &theme,
                    "find-close",
                    "\u{00d7}",
                    ButtonVariant::Ghost,
                    ButtonSize::Sm,
                    ControlState::new(),
                    None,
                )
                .on_click(cx.listener(|_this, _: &ClickEvent, _window, cx| {
                    cx.emit(FindPanelEvent::Close);
                })),
            );

        let replace_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(self.replace_input.clone()),
            )
            .child(panel_button(
                &theme,
                "find-mode",
                mode_label,
                ButtonVariant::Secondary,
                ControlState::new(),
                cx,
                |view, cx| view.toggle_replace_mode(cx),
            ))
            .child(panel_button(
                &theme,
                "find-replace",
                t(lang, "find.replace"),
                ButtonVariant::Secondary,
                ControlState::new().with_disabled(current.is_none()),
                cx,
                |_view, cx| cx.emit(FindPanelEvent::ReplaceCurrentRequested),
            ))
            .child(panel_button(
                &theme,
                "find-replace-all",
                t(lang, "find.replace_all"),
                ButtonVariant::Primary,
                ControlState::new().with_disabled(matches_empty),
                cx,
                |_view, cx| cx.emit(FindPanelEvent::ReplaceAllRequested),
            ));

        skin::glass_panel(&theme)
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(space::S2))
            .p(px(space::S3))
            .w(px(overlay_w))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|_this, ev: &KeyDownEvent, _window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.emit(FindPanelEvent::Close);
                }
                cx.stop_propagation();
            }))
            .child(find_row)
            .child(replace_row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(name: &str, label: &str, extra: &[(&str, AttrValue)]) -> DigElement {
        let mut attributes = Attrs::new();
        if !label.is_empty() {
            attributes.insert("Label", AttrValue::text(label));
        }
        for (key, value) in extra {
            attributes.insert(*key, value.clone());
        }
        DigElement {
            element_name: name.to_string(),
            attributes,
            pos: (0, 0),
        }
    }

    fn circuit(elements: Vec<DigElement>) -> CircuitData {
        CircuitData {
            version: "1".to_string(),
            attributes: Attrs::new(),
            elements,
            wires: Vec::new(),
            origin: None,
        }
    }

    fn doc_with_labels(labels: &[(&str, &str)]) -> SchematicDocument {
        let mut doc = SchematicDocument::new_empty();
        for (index, (name, label)) in labels.iter().enumerate() {
            let attrs = if label.is_empty() {
                Vec::new()
            } else {
                vec![("Label".to_string(), AttrValue::text(*label))]
            };
            doc.add_element(name, (index as i64 * 100, 0), &attrs);
        }
        doc
    }

    #[test]
    fn find_by_label_type_and_attributes() {
        let circuit = circuit(vec![
            element("And", "G1", &[("Bits", AttrValue::text("4"))]),
            element("Or", "g2", &[]),
            element("Tunnel", "", &[("NetName", AttrValue::text("clk"))]),
            element("Not", "INV", &[]),
        ]);

        let any = find_matches(&circuit, "g", FindOptions::default());
        assert_eq!(any.len(), 2);
        assert_eq!(any[0].label, "G1");
        assert_eq!(any[1].label, "g2");

        let case_sensitive = find_matches(
            &circuit,
            "g",
            FindOptions {
                case_sensitive: true,
                scope: FindScope::Any,
            },
        );
        assert_eq!(case_sensitive.len(), 1);
        assert_eq!(case_sensitive[0].label, "g2");

        let by_type = find_matches(
            &circuit,
            "and",
            FindOptions {
                case_sensitive: false,
                scope: FindScope::ElementType,
            },
        );
        assert_eq!(by_type.len(), 1);
        assert_eq!(by_type[0].element_name, "And");

        let by_label = find_matches(
            &circuit,
            "and",
            FindOptions {
                case_sensitive: false,
                scope: FindScope::Label,
            },
        );
        assert!(by_label.is_empty());

        let by_attr_value = find_matches(
            &circuit,
            "clk",
            FindOptions {
                case_sensitive: false,
                scope: FindScope::Attributes,
            },
        );
        assert_eq!(by_attr_value.len(), 1);
        assert_eq!(by_attr_value[0].element_name, "Tunnel");

        let by_attr_key = find_matches(
            &circuit,
            "bits",
            FindOptions {
                case_sensitive: false,
                scope: FindScope::Attributes,
            },
        );
        assert_eq!(by_attr_key.len(), 1);
        assert_eq!(by_attr_key[0].label, "G1");

        let by_attr_value_number = find_matches(
            &circuit,
            "4",
            FindOptions {
                case_sensitive: false,
                scope: FindScope::Attributes,
            },
        );
        assert_eq!(by_attr_value_number.len(), 1);
        assert_eq!(by_attr_value_number[0].label, "G1");
    }

    #[test]
    fn find_matches_tagged_attribute_children() {
        let inverter = AttrValue::Tagged {
            tag: "inverterConfig".to_string(),
            attrs: Vec::new(),
            children: vec![AttrValue::text("In_1")],
            text: String::new(),
        };
        let circuit = circuit(vec![element("And", "G1", &[("inverterConfig", inverter)])]);
        let matches = find_matches(
            &circuit,
            "in_1",
            FindOptions {
                case_sensitive: false,
                scope: FindScope::Attributes,
            },
        );
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].label, "G1");
    }

    #[test]
    fn empty_query_matches_nothing() {
        let circuit = circuit(vec![element("And", "G1", &[])]);
        assert!(find_matches(&circuit, "", FindOptions::default()).is_empty());
        assert!(!element_matches(
            &circuit.elements[0],
            "",
            FindOptions::default()
        ));
    }

    #[test]
    fn next_prev_wrap_and_select() {
        let circuit = circuit(vec![
            element("And", "G1", &[]),
            element("Or", "G2", &[]),
            element("Not", "G3", &[]),
        ]);
        let mut state = FindState::new();
        state.set_query("G");
        state.search(&circuit);
        assert_eq!(state.match_count(), 3);
        assert_eq!(state.current_index(), Some(0));
        assert_eq!(state.current_match().unwrap().label, "G1");

        assert_eq!(state.next().unwrap().label, "G2");
        assert_eq!(state.next().unwrap().label, "G3");
        assert_eq!(state.next().unwrap().label, "G1");
        assert_eq!(state.prev().unwrap().label, "G3");
        assert_eq!(state.prev().unwrap().label, "G2");

        assert_eq!(state.select(2).unwrap().label, "G3");
        assert!(state.select(99).is_none());
        assert_eq!(state.current_index(), Some(2));
    }

    #[test]
    fn search_preserves_current_when_still_matching() {
        let circuit = circuit(vec![
            element("And", "G1", &[]),
            element("Or", "G2", &[]),
            element("Not", "G3", &[]),
        ]);
        let mut state = FindState::new();
        state.set_query("G");
        state.search(&circuit);
        assert!(state.next().is_some());
        // Re-searching the same circuit keeps the selected element.
        state.search(&circuit);
        assert_eq!(state.current_match().unwrap().label, "G2");

        state.set_query("G1");
        assert!(state.matches().is_empty());
        state.search(&circuit);
        assert_eq!(state.current_match().unwrap().label, "G1");
    }

    #[test]
    fn options_changes_clear_stale_matches() {
        let circuit = circuit(vec![element("And", "G1", &[])]);
        let mut state = FindState::new();
        state.set_query("G");
        state.search(&circuit);
        assert_eq!(state.match_count(), 1);
        assert!(state.set_case_sensitive(true));
        assert!(state.matches().is_empty());
        assert!(state.current_match().is_none());
        state.search(&circuit);
        assert_eq!(state.match_count(), 1);
        assert!(state.set_scope(FindScope::ElementType));
        assert!(state.matches().is_empty());
        state.search(&circuit);
        assert!(state.matches().is_empty());
        state.clear();
        assert!(state.query().is_empty());
        assert!(state.matches().is_empty());
    }

    #[test]
    fn replace_current_whole_label_advances() {
        let mut doc = doc_with_labels(&[("And", "G1"), ("Or", "G2"), ("Not", "G3")]);
        let mut state = FindState::new();
        state.set_query("G");
        state.set_replacement("X");
        state.search(doc.circuit());

        let result = state.replace_current(&mut doc).unwrap().unwrap();
        assert_eq!(result.element_index, 0);
        assert_eq!(result.old_label, "G1");
        assert_eq!(result.new_label, "X");
        assert_eq!(doc.circuit().elements[0].attributes.label(), "X");
        assert_eq!(state.match_count(), 2);
        assert_eq!(state.current_match().unwrap().label, "G2");

        let result = state.replace_current(&mut doc).unwrap().unwrap();
        assert_eq!(result.old_label, "G2");
        assert_eq!(state.current_match().unwrap().label, "G3");

        let result = state.replace_current(&mut doc).unwrap().unwrap();
        assert_eq!(result.old_label, "G3");
        assert!(state.matches().is_empty());
        assert!(state.current_match().is_none());
        assert!(state.replace_current(&mut doc).unwrap().is_none());
    }

    #[test]
    fn replace_current_substring_mode() {
        let mut doc = doc_with_labels(&[("Tunnel", "net_a"), ("Tunnel", "NetB")]);
        let mut state = FindState::new();
        state.set_query("net");
        state.set_replacement("sig");
        state.set_replace_mode(ReplaceMode::Substring);
        state.search(doc.circuit());
        assert_eq!(state.match_count(), 2);

        let result = state.replace_current(&mut doc).unwrap().unwrap();
        assert_eq!(result.new_label, "sig_a");
        assert_eq!(doc.circuit().elements[0].attributes.label(), "sig_a");
        assert_eq!(state.current_match().unwrap().label, "NetB");

        let result = state.replace_current(&mut doc).unwrap().unwrap();
        assert_eq!(result.new_label, "sigB");
        assert_eq!(doc.circuit().elements[1].attributes.label(), "sigB");
        assert!(state.matches().is_empty());
    }

    #[test]
    fn replace_all_only_touches_label_matches() {
        let mut doc = doc_with_labels(&[("And", "G1"), ("Or", "G2"), ("Not", "INV")]);
        let mut state = FindState::new();
        state.set_query("G");
        state.set_replacement("X");
        state.search(doc.circuit());
        assert_eq!(state.replace_all(&mut doc).unwrap(), 2);
        assert_eq!(doc.circuit().elements[0].attributes.label(), "X");
        assert_eq!(doc.circuit().elements[1].attributes.label(), "X");
        assert_eq!(doc.circuit().elements[2].attributes.label(), "INV");
        assert!(state.matches().is_empty());

        // A type-only query does not clobber labels that do not contain it.
        let mut doc = doc_with_labels(&[("And", "G1"), ("And", "G2")]);
        let mut state = FindState::new();
        state.set_query("And");
        state.set_scope(FindScope::ElementType);
        state.set_replacement("X");
        state.search(doc.circuit());
        assert_eq!(state.match_count(), 2);
        assert_eq!(state.replace_all(&mut doc).unwrap(), 0);
        assert_eq!(doc.circuit().elements[0].attributes.label(), "G1");
        assert_eq!(doc.circuit().elements[1].attributes.label(), "G2");
    }

    #[test]
    fn replace_rejected_when_document_is_locked() {
        let mut doc = doc_with_labels(&[("And", "G1")]);
        doc.set_locked(true).unwrap();
        let mut state = FindState::new();
        state.set_query("G");
        state.set_replacement("X");
        state.search(doc.circuit());
        assert_eq!(
            state.replace_current(&mut doc),
            Err(crate::document::LOCKED_ERROR.to_string())
        );
        assert_eq!(
            state.replace_all(&mut doc),
            Err(crate::document::LOCKED_ERROR.to_string())
        );
        assert_eq!(doc.circuit().elements[0].attributes.label(), "G1");
    }

    #[test]
    fn replace_label_text_handles_case_and_multiple_matches() {
        assert_eq!(
            replace_label_text("G1", "G", "U", true),
            Some("U1".to_string())
        );
        assert_eq!(replace_label_text("G1", "g", "U", true), None);
        assert_eq!(
            replace_label_text("G1", "g", "U", false),
            Some("U1".to_string())
        );
        assert_eq!(
            replace_label_text("a-a", "a", "b", true),
            Some("b-b".to_string())
        );
        assert_eq!(
            replace_label_text("NetA", "net", "sig", false),
            Some("sigA".to_string())
        );
        assert_eq!(replace_label_text("abc", "", "x", true), None);
        assert_eq!(replace_label_text("abc", "z", "x", true), None);
        assert_eq!(
            replace_label_text("a", "a", "aa", true),
            Some("aa".to_string())
        );
    }

    #[test]
    fn scope_cycles_and_labels() {
        let mut scope = FindScope::Any;
        let mut seen = Vec::new();
        for _ in 0..FindScope::ALL.len() {
            seen.push(scope);
            assert!(!scope.label_key().is_empty());
            scope = scope.next();
        }
        assert_eq!(scope, FindScope::Any);
        assert_eq!(seen, FindScope::ALL.to_vec());
        assert_eq!(ReplaceMode::WholeLabel.next(), ReplaceMode::Substring);
        assert_eq!(ReplaceMode::Substring.next(), ReplaceMode::WholeLabel);
    }
}
