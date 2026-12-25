//! Help center view: searchable entry list, category filter, recent entries
//! and a detail pane that renders lightweight heading / bullet / code blocks.

use std::ops::Range;

use gpui::{
    Div, ElementId, FontWeight, HighlightStyle, ParentElement, Rgba, SharedString,
    StatefulInteractiveElement, Styled, StyledText, div, prelude::*, px,
};

use super::Handler;
use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::widgets::{self, space, transparent};

/// One help article.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpEntry {
    pub id: String,
    pub title: String,
    pub category: String,
    pub keywords: Vec<String>,
    pub aliases: Vec<String>,
    pub body: String,
}

impl HelpEntry {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        category: impl Into<String>,
        body: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            category: category.into(),
            keywords: Vec::new(),
            aliases: Vec::new(),
            body: body.into(),
        }
    }

    pub fn with_keywords<I, S>(mut self, keywords: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }

    pub fn with_aliases<I, S>(mut self, aliases: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.aliases = aliases.into_iter().map(Into::into).collect();
        self
    }
}

/// A scored search hit referencing an entry by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HelpHit {
    pub index: usize,
    pub score: u32,
}

/// A parsed block of help body text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HelpBlock {
    Heading(String),
    Paragraph(String),
    Bullet(String),
    Code(String),
}

/// Builds a lowercase copy of `text` plus a byte map from the lowercase copy
/// back to char boundaries in the original string.
fn lowercase_with_map(text: &str) -> (String, Vec<usize>) {
    let mut lowered = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len() + 1);
    for (index, ch) in text.char_indices() {
        let start = lowered.len();
        for lower in ch.to_lowercase() {
            lowered.push(lower);
        }
        for _ in start..lowered.len() {
            map.push(index);
        }
    }
    map.push(text.len());
    (lowered, map)
}

/// Finds every non-overlapping case-insensitive occurrence of `needle` in
/// `text`, returning byte ranges into the original string.
pub fn find_all(text: &str, needle: &str) -> Vec<Range<usize>> {
    if text.is_empty() || needle.is_empty() {
        return Vec::new();
    }
    let needle_lower = needle.to_lowercase();
    if needle_lower.is_empty() {
        return Vec::new();
    }
    let (lowered, map) = lowercase_with_map(text);
    lowered
        .match_indices(&needle_lower)
        .map(|(start, matched)| map[start]..map[start + matched.len()])
        .collect()
}

/// Highlight ranges for all whitespace-separated query terms, merged and
/// sorted. Ranges are char-safe byte offsets into `text`.
pub fn highlight_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for term in query.split_whitespace() {
        ranges.extend(find_all(text, term));
    }
    ranges.sort_by_key(|range| (range.start, range.end));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut()
            && range.start <= last.end
        {
            if range.end > last.end {
                last.end = range.end;
            }
            continue;
        }
        merged.push(range);
    }
    merged
}

fn score_term(entry: &HelpEntry, term: &str) -> Option<u32> {
    let mut best: Option<u32> = None;
    let mut bump = |score: u32| {
        best = Some(best.map_or(score, |current| current.max(score)));
    };
    let title = entry.title.to_lowercase();
    if title == term {
        bump(100);
    } else if title.starts_with(term) {
        bump(70);
    } else if title.contains(term) {
        bump(45);
    }
    for alias in &entry.aliases {
        let alias = alias.to_lowercase();
        if alias == term {
            bump(35);
        } else if alias.contains(term) {
            bump(22);
        }
    }
    for keyword in &entry.keywords {
        let keyword = keyword.to_lowercase();
        if keyword == term {
            bump(28);
        } else if keyword.contains(term) {
            bump(16);
        }
    }
    if entry.category.to_lowercase().contains(term) {
        bump(10);
    }
    if entry.body.to_lowercase().contains(term) {
        bump(6);
    }
    best
}

/// Searches entries. Every whitespace-separated term must match somewhere;
/// results are sorted by descending score, then original order.
pub fn search_entries(entries: &[HelpEntry], query: &str) -> Vec<HelpHit> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|term| term.to_lowercase())
        .collect();
    if terms.is_empty() {
        return entries
            .iter()
            .enumerate()
            .map(|(index, _)| HelpHit { index, score: 0 })
            .collect();
    }
    let mut hits = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let mut total = 0u32;
        let mut matched_all = true;
        for term in &terms {
            match score_term(entry, term) {
                Some(score) => total += score,
                None => {
                    matched_all = false;
                    break;
                }
            }
        }
        if matched_all {
            hits.push(HelpHit {
                index,
                score: total,
            });
        }
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.index.cmp(&b.index)));
    hits
}

/// Parses a lightweight markdown-like body into blocks.
///
/// Supports `#` headings, `-` / `*` / bullet bullets, fenced code blocks and
/// paragraphs (consecutive plain lines joined with a space).
pub fn parse_help_body(body: &str) -> Vec<HelpBlock> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let mut code: Vec<String> = Vec::new();
    let mut in_code = false;

    fn flush_paragraph(paragraph: &mut Vec<String>, blocks: &mut Vec<HelpBlock>) {
        if !paragraph.is_empty() {
            blocks.push(HelpBlock::Paragraph(paragraph.join(" ")));
            paragraph.clear();
        }
    }

    for raw in body.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            if in_code {
                blocks.push(HelpBlock::Code(code.join("\n")));
                code.clear();
                in_code = false;
            } else {
                flush_paragraph(&mut paragraph, &mut blocks);
                in_code = true;
            }
            continue;
        }
        if in_code {
            code.push(line.to_owned());
            continue;
        }
        if trimmed.is_empty() {
            flush_paragraph(&mut paragraph, &mut blocks);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('#') {
            let rest = rest.trim_start_matches('#');
            if rest.starts_with(' ') || rest.starts_with('\t') {
                flush_paragraph(&mut paragraph, &mut blocks);
                let text = rest.trim();
                if !text.is_empty() {
                    blocks.push(HelpBlock::Heading(text.to_owned()));
                }
                continue;
            }
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("\u{2022} "))
        {
            flush_paragraph(&mut paragraph, &mut blocks);
            let text = rest.trim();
            if !text.is_empty() {
                blocks.push(HelpBlock::Bullet(text.to_owned()));
            }
            continue;
        }
        paragraph.push(trimmed.to_owned());
    }
    if in_code {
        blocks.push(HelpBlock::Code(code.join("\n")));
    } else {
        flush_paragraph(&mut paragraph, &mut blocks);
    }
    blocks
}

/// `(category, count)` pairs in first-seen order.
pub fn category_counts(entries: &[HelpEntry]) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for entry in entries {
        if let Some((_, count)) = counts.iter_mut().find(|(name, _)| name == &entry.category) {
            *count += 1;
        } else {
            counts.push((entry.category.clone(), 1));
        }
    }
    counts
}

/// Finds an entry index by id.
pub fn entry_by_id(entries: &[HelpEntry], id: &str) -> Option<usize> {
    entries.iter().position(|entry| entry.id == id)
}

/// Indices of entries in a category (`None` or empty string means all).
pub fn filter_by_category(entries: &[HelpEntry], category: Option<&str>) -> Vec<usize> {
    match category {
        None | Some("") => (0..entries.len()).collect(),
        Some(category) => entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.category == category)
            .map(|(index, _)| index)
            .collect(),
    }
}

/// Groups the given entry indices by category, preserving first-seen category
/// order and index order within each group.
pub fn group_by_category(entries: &[HelpEntry], indices: &[usize]) -> Vec<(String, Vec<usize>)> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for &index in indices {
        let Some(entry) = entries.get(index) else {
            continue;
        };
        if let Some((_, members)) = groups
            .iter_mut()
            .find(|(category, _)| category == &entry.category)
        {
            members.push(index);
        } else {
            groups.push((entry.category.clone(), vec![index]));
        }
    }
    groups
}

/// Resolves recent entry ids to unique, valid entry indices in order.
pub fn recent_indices(entries: &[HelpEntry], recent: &[String]) -> Vec<usize> {
    let mut indices = Vec::new();
    for id in recent {
        if let Some(index) = entry_by_id(entries, id)
            && !indices.contains(&index)
        {
            indices.push(index);
        }
    }
    indices
}

/// Position of the selected entry inside a hit list.
pub fn hit_position(hits: &[HelpHit], selected: Option<usize>) -> Option<usize> {
    selected.and_then(|index| hits.iter().position(|hit| hit.index == index))
}

/// Next hit position with wrap-around. `current` is a position in `0..len`.
pub fn next_hit(len: usize, current: Option<usize>, forward: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match current {
        None => Some(if forward { 0 } else { len - 1 }),
        Some(current) => {
            let current = current % len;
            Some(if forward {
                (current + 1) % len
            } else {
                (current + len - 1) % len
            })
        }
    }
}

/// Labels for the help center. `from_lang` fills shared i18n keys; callers
/// override the remaining strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HelpLabels {
    pub title: String,
    pub empty: String,
    pub search_placeholder: String,
    pub all: String,
    pub recent: String,
    pub no_selection: String,
    pub keywords: String,
    pub aliases: String,
}

impl HelpLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            title: t(lang, "menu.help").to_owned(),
            empty: t(lang, "palette.empty").to_owned(),
            search_placeholder: t(lang, "panel.search_placeholder").to_owned(),
            ..Self::default()
        }
    }
}

/// Props accepted by [`render`] / [`render_with_handlers`].
#[derive(Clone, Debug)]
pub struct HelpProps {
    pub id: String,
    pub entries: Vec<HelpEntry>,
    pub query: String,
    pub selected: Option<usize>,
    pub category: Option<String>,
    pub recent: Vec<String>,
    pub labels: HelpLabels,
}

impl Default for HelpProps {
    fn default() -> Self {
        Self {
            id: "help".to_owned(),
            entries: Vec::new(),
            query: String::new(),
            selected: None,
            category: None,
            recent: Vec::new(),
            labels: HelpLabels::default(),
        }
    }
}

/// Emitted when an entry row is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntrySelected {
    pub index: usize,
}

/// Emitted when the search box is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchFocused;

/// Emitted when the search clear button is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchCleared;

/// Emitted when the previous / next hit buttons are clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitStep {
    pub forward: bool,
}

/// Emitted when a category chip is clicked (`None` clears the filter).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategorySelected {
    pub category: Option<String>,
}

/// Optional callbacks for the help center.
#[derive(Clone, Default)]
pub struct HelpHandlers {
    pub on_select: Option<Handler<EntrySelected>>,
    pub on_search_focus: Option<Handler<SearchFocused>>,
    pub on_search_clear: Option<Handler<SearchCleared>>,
    pub on_hit_step: Option<Handler<HitStep>>,
    pub on_category: Option<Handler<CategorySelected>>,
}

/// Renders the help center without callbacks.
pub fn render(theme: &Theme, props: &HelpProps) -> Div {
    render_with_handlers(theme, props, HelpHandlers::default())
}

/// Renders the help center with optional callbacks.
pub fn render_with_handlers(theme: &Theme, props: &HelpProps, handlers: HelpHandlers) -> Div {
    render_with_search(theme, props, handlers, None)
}

/// Renders the help center with an optional caller-supplied search input
/// element (for example an IME-capable text field) replacing the built-in
/// search box.
pub fn render_with_search(
    theme: &Theme,
    props: &HelpProps,
    handlers: HelpHandlers,
    search: Option<gpui::AnyElement>,
) -> Div {
    let tokens = &theme.tokens;
    let hits = visible_hits(props);
    let root = div()
        .flex()
        .flex_col()
        .size_full()
        .bg(tokens.bg)
        .text_color(tokens.ink)
        .child(render_header(theme, props, &hits, &handlers, search));
    let mut body = div().flex().flex_row().flex_1().min_h(px(0.));
    body = body.child(render_list(theme, props, &hits, &handlers));
    body = body.child(render_detail(theme, props));
    root.child(body)
}

fn visible_hits(props: &HelpProps) -> Vec<HelpHit> {
    let mut hits = search_entries(&props.entries, &props.query);
    if let Some(category) = props.category.as_deref()
        && !category.is_empty()
    {
        hits.retain(|hit| {
            props
                .entries
                .get(hit.index)
                .is_some_and(|entry| entry.category == category)
        });
    }
    hits
}

fn render_header(
    theme: &Theme,
    props: &HelpProps,
    hits: &[HelpHit],
    handlers: &HelpHandlers,
    search: Option<gpui::AnyElement>,
) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let mut left = div().flex().flex_row().items_center().gap(px(space::S2));
    if !labels.title.is_empty() {
        left = left.child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink)
                .whitespace_nowrap()
                .child(labels.title.clone()),
        );
    }

    let search = if let Some(search) = search {
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S1))
            .flex_1()
            .max_w(px(theme.layout.palette_width))
            .child(div().flex_1().min_w(px(0.)).child(search));
        if !props.query.is_empty() {
            row = row.child(render_hit_controls(theme, props, hits, handlers));
        }
        row.into_any_element()
    } else {
        let mut search = widgets::input_container(
            theme,
            ElementId::Name(SharedString::from(format!("{}-search", props.id))),
            widgets::InputState::new(),
            None,
        )
        .flex_1()
        .max_w(px(theme.layout.palette_width));
        if let Some(callback) = &handlers.on_search_focus {
            let callback = callback.clone();
            search = search.on_click(move |_, window, cx| callback(&SearchFocused, window, cx));
        }
        if props.query.is_empty() {
            if !labels.search_placeholder.is_empty() {
                search = search.child(widgets::input_placeholder(
                    theme,
                    labels.search_placeholder.clone(),
                ));
            }
        } else {
            search = search.child(props.query.clone());
        }
        if !props.query.is_empty() {
            let position = hit_position(hits, props.selected);
            let counter = match position {
                Some(position) => format!("{} / {}", position + 1, hits.len()),
                None => format!("0 / {}", hits.len()),
            };
            search = search.child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .whitespace_nowrap()
                    .child(counter),
            );
            search = search.child(render_hit_controls(theme, props, hits, handlers));
        }
        search.into_any_element()
    };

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
        .child(left)
        .child(search)
}

fn render_hit_controls(
    theme: &Theme,
    props: &HelpProps,
    hits: &[HelpHit],
    handlers: &HelpHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let mut controls = div().flex().flex_row().items_center().gap(px(space::S1));
    if props.query.is_empty() {
        return controls;
    }
    let position = hit_position(hits, props.selected);
    let counter = match position {
        Some(position) => format!("{} / {}", position + 1, hits.len()),
        None => format!("0 / {}", hits.len()),
    };
    controls = controls.child(
        div()
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink3)
            .whitespace_nowrap()
            .child(counter),
    );
    let mut prev = widgets::icon_button_glyph(
        theme,
        ElementId::Name(SharedString::from(format!("{}-prev", props.id))),
        "\u{2039}",
        widgets::ButtonVariant::Ghost,
        widgets::ButtonSize::Sm,
        widgets::ControlState::new(),
        None,
    );
    if let Some(callback) = &handlers.on_hit_step {
        let callback = callback.clone();
        prev = prev.on_click(move |_, window, cx| {
            callback(&HitStep { forward: false }, window, cx);
        });
    }
    let mut next = widgets::icon_button_glyph(
        theme,
        ElementId::Name(SharedString::from(format!("{}-next", props.id))),
        "\u{203a}",
        widgets::ButtonVariant::Ghost,
        widgets::ButtonSize::Sm,
        widgets::ControlState::new(),
        None,
    );
    if let Some(callback) = &handlers.on_hit_step {
        let callback = callback.clone();
        next = next.on_click(move |_, window, cx| {
            callback(&HitStep { forward: true }, window, cx);
        });
    }
    let mut clear = widgets::icon_button_glyph(
        theme,
        ElementId::Name(SharedString::from(format!("{}-clear", props.id))),
        "\u{00d7}",
        widgets::ButtonVariant::Ghost,
        widgets::ButtonSize::Sm,
        widgets::ControlState::new(),
        None,
    );
    if let Some(callback) = &handlers.on_search_clear {
        let callback = callback.clone();
        clear = clear.on_click(move |_, window, cx| callback(&SearchCleared, window, cx));
    }
    controls.child(prev).child(next).child(clear)
}

fn render_list(theme: &Theme, props: &HelpProps, hits: &[HelpHit], handlers: &HelpHandlers) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let mut list = div()
        .flex()
        .flex_col()
        .w(px(theme.layout.left_panel))
        .flex_shrink_0()
        .h_full()
        .bg(tokens.surface)
        .border_r_1()
        .border_color(tokens.line);

    let counts = category_counts(&props.entries);
    if !counts.is_empty() {
        let mut chips = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S1))
            .px(px(space::S2))
            .py(px(space::S2))
            .border_b_1()
            .border_color(tokens.line);
        if !labels.all.is_empty() {
            let selected = props.category.is_none();
            chips = chips.child(render_category_chip(
                theme,
                props,
                ElementId::Name(SharedString::from(format!("{}-cat-all", props.id))),
                format!("{} {}", labels.all, props.entries.len()),
                selected,
                None,
                handlers,
            ));
        }
        for (index, (category, count)) in counts.iter().enumerate() {
            let selected = props.category.as_deref() == Some(category.as_str());
            let next = if selected {
                None
            } else {
                Some(category.clone())
            };
            chips = chips.child(render_category_chip(
                theme,
                props,
                ElementId::Name(SharedString::from(format!("{}-cat-{index}", props.id))),
                format!("{category} {count}"),
                selected,
                next,
                handlers,
            ));
        }
        list = list.child(chips);
    }

    let mut scroll = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-list",
            props.id
        ))))
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll();

    if props.entries.is_empty() || hits.is_empty() {
        scroll = scroll.child(
            div()
                .p(px(space::S3))
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(labels.empty.clone()),
        );
        return list.child(scroll);
    }

    let query_active = !props.query.trim().is_empty();
    if query_active {
        for hit in hits {
            scroll = scroll.child(render_entry_row(
                theme,
                props,
                hit.index,
                props.selected == Some(hit.index),
                &props.query,
                handlers,
            ));
        }
        return list.child(scroll);
    }

    let recent = if props.category.is_none() {
        recent_indices(&props.entries, &props.recent)
    } else {
        Vec::new()
    };
    if !recent.is_empty() {
        if !labels.recent.is_empty() {
            scroll = scroll.child(widgets::section_header(
                theme,
                labels.recent.clone(),
                Some(&recent.len().to_string()),
            ));
        }
        for &index in &recent {
            scroll = scroll.child(render_entry_row(
                theme,
                props,
                index,
                props.selected == Some(index),
                "",
                handlers,
            ));
        }
    }
    let remaining: Vec<usize> = hits
        .iter()
        .map(|hit| hit.index)
        .filter(|index| !recent.contains(index))
        .collect();
    for (category, members) in group_by_category(&props.entries, &remaining) {
        scroll = scroll.child(widgets::section_header(
            theme,
            category,
            Some(&members.len().to_string()),
        ));
        for index in members {
            scroll = scroll.child(render_entry_row(
                theme,
                props,
                index,
                props.selected == Some(index),
                "",
                handlers,
            ));
        }
    }
    list.child(scroll)
}

fn render_category_chip(
    theme: &Theme,
    props: &HelpProps,
    id: ElementId,
    label: String,
    selected: bool,
    category: Option<String>,
    handlers: &HelpHandlers,
) -> gpui::Stateful<Div> {
    let tokens = &theme.tokens;
    let clear = transparent(tokens.surface);
    let mut chip = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .h(px(theme.layout.row))
        .px(px(space::S2))
        .rounded(px(theme.radii.sm))
        .text_size(px(theme.sizes.xs))
        .whitespace_nowrap()
        .cursor_pointer()
        .bg(if selected { tokens.accent_soft } else { clear })
        .text_color(if selected { tokens.accent } else { tokens.ink2 })
        .hover(|style| style.bg(tokens.hover))
        .child(label);
    if let Some(callback) = &handlers.on_category {
        let callback = callback.clone();
        let id = props.id.clone();
        chip = chip.on_click(move |_, window, cx| {
            let _ = &id;
            callback(
                &CategorySelected {
                    category: category.clone(),
                },
                window,
                cx,
            );
        });
    }
    chip
}

fn render_entry_row(
    theme: &Theme,
    props: &HelpProps,
    index: usize,
    selected: bool,
    query: &str,
    handlers: &HelpHandlers,
) -> gpui::Stateful<Div> {
    let tokens = &theme.tokens;
    let Some(entry) = props.entries.get(index) else {
        return div().id(ElementId::named_usize(
            SharedString::from(format!("{}-entry", props.id)),
            index,
        ));
    };
    let clear = transparent(tokens.surface);
    let mut row = div()
        .id(ElementId::named_usize(
            SharedString::from(format!("{}-entry", props.id)),
            index,
        ))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S2))
        .py(px(space::S2))
        .pr(px(space::S3))
        .pl(px(space::S2))
        .bg(if selected { tokens.accent_soft } else { clear })
        .border_b_1()
        .border_color(tokens.line)
        .cursor_pointer()
        .hover(|style| style.bg(tokens.hover))
        .child(
            div()
                .flex_shrink_0()
                .w(px(widgets::ACCENT_STROKE))
                .h(px(theme.layout.row))
                .rounded(px(theme.radii.xs))
                .bg(if selected { tokens.accent } else { clear }),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.))
                .gap(px(space::S0))
                .child(highlighted_text(
                    theme,
                    &entry.title,
                    query,
                    theme.sizes.sm,
                    tokens.ink,
                    FontWeight::SEMIBOLD,
                ))
                .child(
                    div()
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink3)
                        .truncate()
                        .child(entry.category.clone()),
                ),
        );
    if let Some(callback) = &handlers.on_select {
        let callback = callback.clone();
        row = row.on_click(move |_, window, cx| {
            callback(&EntrySelected { index }, window, cx);
        });
    }
    row
}

fn render_detail(theme: &Theme, props: &HelpProps) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let Some(entry) = props.selected.and_then(|index| props.entries.get(index)) else {
        return div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .items_center()
            .justify_center()
            .child(widgets::empty_state(
                theme,
                if labels.no_selection.is_empty() {
                    labels.empty.clone()
                } else {
                    labels.no_selection.clone()
                },
                None,
            ));
    };

    let mut detail = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-detail",
            props.id
        ))))
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .p(px(space::S4))
        .overflow_y_scroll();

    let mut header = div().flex().flex_col().gap(px(space::S2)).child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .child(widgets::badge(theme, entry.category.clone()))
            .child(highlighted_text(
                theme,
                &entry.title,
                &props.query,
                theme.sizes.lg,
                tokens.ink,
                FontWeight::SEMIBOLD,
            )),
    );
    if !entry.keywords.is_empty() || !entry.aliases.is_empty() {
        let mut tags = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(space::S1));
        if !labels.keywords.is_empty() && !entry.keywords.is_empty() {
            tags = tags.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!("{}:", labels.keywords)),
            );
        }
        for keyword in &entry.keywords {
            tags = tags.child(widgets::badge(theme, keyword.clone()));
        }
        if !labels.aliases.is_empty() && !entry.aliases.is_empty() {
            tags = tags.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .child(format!("{}:", labels.aliases)),
            );
        }
        for alias in &entry.aliases {
            tags = tags.child(widgets::badge(theme, alias.clone()));
        }
        header = header.child(tags);
    }
    detail = detail.child(header);

    for block in parse_help_body(&entry.body) {
        detail = detail.child(render_block(theme, &block, &props.query));
    }
    div()
        .flex()
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .child(detail)
}

fn render_block(theme: &Theme, block: &HelpBlock, query: &str) -> Div {
    let tokens = &theme.tokens;
    match block {
        HelpBlock::Heading(text) => highlighted_text(
            theme,
            text,
            query,
            theme.sizes.md,
            tokens.ink,
            FontWeight::SEMIBOLD,
        ),
        HelpBlock::Paragraph(text) => highlighted_text(
            theme,
            text,
            query,
            theme.sizes.sm,
            tokens.ink2,
            FontWeight::NORMAL,
        ),
        HelpBlock::Bullet(text) => div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(space::S2))
            .child(
                div()
                    .text_size(px(theme.sizes.sm))
                    .text_color(tokens.accent)
                    .child("\u{2022}"),
            )
            .child(highlighted_text(
                theme,
                text,
                query,
                theme.sizes.sm,
                tokens.ink2,
                FontWeight::NORMAL,
            )),
        HelpBlock::Code(text) => {
            let mut code = div()
                .flex()
                .flex_col()
                .gap(px(space::S0))
                .px(px(space::S3))
                .py(px(space::S2))
                .rounded(px(theme.radii.sm))
                .bg(tokens.raised)
                .border_1()
                .border_color(tokens.line);
            for line in text.lines() {
                code = code.child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_size(px(theme.sizes.xs))
                        .text_color(tokens.ink)
                        .whitespace_nowrap()
                        .child(line.to_owned()),
                );
            }
            code
        }
    }
}

fn highlighted_text(
    theme: &Theme,
    text: &str,
    query: &str,
    size: f32,
    color: Rgba,
    weight: FontWeight,
) -> Div {
    let ranges = highlight_ranges(text, query);
    let el = div()
        .text_size(px(size))
        .font_weight(weight)
        .text_color(color);
    if ranges.is_empty() {
        el.child(text.to_owned())
    } else {
        let highlight = HighlightStyle {
            color: Some(theme.tokens.accent.into()),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        el.child(
            StyledText::new(SharedString::from(text.to_owned()))
                .with_highlights(ranges.into_iter().map(|range| (range, highlight))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<HelpEntry> {
        vec![
            HelpEntry::new(
                "waveform",
                "Waveform Viewer",
                "Analysis",
                "# Overview\nWaveform shows signal transitions over time.\n\n- Drag cursor A and B\n- Press F to fit\n\n```\nclk 0 1 0 1\n```\nUse the delta readout.",
            )
            .with_keywords(["timing", "cursor", "signal"])
            .with_aliases(["scope", "波形"]),
            HelpEntry::new(
                "fsm",
                "Finite State Machine",
                "Tools",
                "Design states and transitions.\n\n## Editing\nDouble click a state to rename it.",
            )
            .with_keywords(["state", "transition"])
            .with_aliases(["automaton"]),
            HelpEntry::new(
                "shortcuts",
                "Keyboard Shortcuts",
                "Reference",
                "Global shortcuts:\n- Ctrl+S save\n- Ctrl+Z undo",
            )
            .with_keywords(["keys", "hotkeys"]),
        ]
    }

    #[test]
    fn find_all_is_case_insensitive_and_char_safe() {
        assert_eq!(
            find_all("Hello hello HELLO", "hello"),
            vec![0..5, 6..11, 12..17]
        );
        assert_eq!(find_all("波形查看器", "波形"), vec![0..6]);
        assert_eq!(find_all("abc", ""), Vec::<Range<usize>>::new());
        assert_eq!(find_all("abc", "zzz"), Vec::<Range<usize>>::new());
        // Multi-byte characters before the match keep byte offsets valid.
        let text = "中文 Waveform 波形";
        let ranges = find_all(text, "wave");
        assert_eq!(ranges.len(), 1);
        assert_eq!(&text[ranges[0].clone()], "Wave");
        let ranges = find_all(text, "波形");
        assert_eq!(ranges.len(), 1);
        assert_eq!(&text[ranges[0].clone()], "波形");
    }

    #[test]
    fn highlight_ranges_merge_overlaps() {
        let ranges = highlight_ranges("waveform viewer", "wave form");
        assert_eq!(ranges, vec![0..8]);
        let ranges = highlight_ranges("alpha beta", "beta alpha");
        assert_eq!(ranges, vec![0..5, 6..10]);
        assert!(highlight_ranges("alpha", "  ").is_empty());
    }

    #[test]
    fn search_scores_title_over_body_and_requires_all_terms() {
        let entries = sample_entries();
        let hits = search_entries(&entries, "wave");
        assert_eq!(hits[0].index, 0);
        assert!(hits[0].score > 0);

        let hits = search_entries(&entries, "state");
        assert_eq!(hits[0].index, 1);

        let hits = search_entries(&entries, "waveform cursor");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].index, 0);

        let hits = search_entries(&entries, "waveform fsm");
        assert!(hits.is_empty());

        let hits = search_entries(&entries, "波形");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].index, 0);

        let hits = search_entries(&entries, "  ");
        assert_eq!(hits.len(), entries.len());
        assert!(hits.iter().all(|hit| hit.score == 0));
    }

    #[test]
    fn exact_title_outranks_body_match() {
        let entries = vec![
            HelpEntry::new("a", "Other", "Cat", "mentions waveform in body"),
            HelpEntry::new("b", "Waveform", "Cat", "nothing here"),
        ];
        let hits = search_entries(&entries, "waveform");
        assert_eq!(hits[0].index, 1);
        assert_eq!(hits[1].index, 0);
    }

    #[test]
    fn parse_body_handles_headings_bullets_code_and_paragraphs() {
        let blocks = parse_help_body(
            "# Title\nline one\nline two\n\n- bullet one\n* bullet two\n\n```\ncode 1\ncode 2\n```\nafter",
        );
        assert_eq!(
            blocks,
            vec![
                HelpBlock::Heading("Title".to_owned()),
                HelpBlock::Paragraph("line one line two".to_owned()),
                HelpBlock::Bullet("bullet one".to_owned()),
                HelpBlock::Bullet("bullet two".to_owned()),
                HelpBlock::Code("code 1\ncode 2".to_owned()),
                HelpBlock::Paragraph("after".to_owned()),
            ]
        );
        assert_eq!(
            parse_help_body("```\nunclosed"),
            vec![HelpBlock::Code("unclosed".to_owned())]
        );
        assert!(parse_help_body("").is_empty());
    }

    #[test]
    fn category_helpers_preserve_order() {
        let entries = sample_entries();
        assert_eq!(
            category_counts(&entries),
            vec![
                ("Analysis".to_owned(), 1),
                ("Tools".to_owned(), 1),
                ("Reference".to_owned(), 1),
            ]
        );
        assert_eq!(entry_by_id(&entries, "fsm"), Some(1));
        assert_eq!(entry_by_id(&entries, "missing"), None);
        assert_eq!(filter_by_category(&entries, None), vec![0, 1, 2]);
        assert_eq!(filter_by_category(&entries, Some("")), vec![0, 1, 2]);
        assert_eq!(filter_by_category(&entries, Some("Tools")), vec![1]);
        let groups = group_by_category(&entries, &[2, 0, 1, 99]);
        assert_eq!(
            groups,
            vec![
                ("Reference".to_owned(), vec![2]),
                ("Analysis".to_owned(), vec![0]),
                ("Tools".to_owned(), vec![1]),
            ]
        );
    }

    #[test]
    fn recent_and_hit_navigation_wrap() {
        let entries = sample_entries();
        let recent = vec![
            "fsm".to_owned(),
            "missing".to_owned(),
            "fsm".to_owned(),
            "waveform".to_owned(),
        ];
        assert_eq!(recent_indices(&entries, &recent), vec![1, 0]);

        let hits = search_entries(&entries, "wave");
        assert_eq!(hit_position(&hits, Some(0)), Some(0));
        assert_eq!(hit_position(&hits, Some(2)), None);
        assert_eq!(next_hit(3, None, true), Some(0));
        assert_eq!(next_hit(3, None, false), Some(2));
        assert_eq!(next_hit(3, Some(2), true), Some(0));
        assert_eq!(next_hit(3, Some(0), false), Some(2));
        assert_eq!(next_hit(0, None, true), None);
    }

    #[test]
    fn labels_use_i18n_defaults() {
        let zh = HelpLabels::from_lang(Language::Zh);
        assert_eq!(zh.title, t(Language::Zh, "menu.help"));
        assert_eq!(zh.empty, t(Language::Zh, "palette.empty"));
        assert_eq!(
            zh.search_placeholder,
            t(Language::Zh, "panel.search_placeholder")
        );
        let en = HelpLabels::from_lang(Language::En);
        assert_eq!(en.title, t(Language::En, "menu.help"));
    }
}
