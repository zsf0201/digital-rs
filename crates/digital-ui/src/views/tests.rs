//! Test runner result table: pass/fail rows, expected vs actual values,
//! descriptions, duration and row-click callbacks.

use gpui::{
    Div, ElementId, FontWeight, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div, prelude::*, px,
};

use super::Handler;
use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::tokens::ThemeTokens;
use crate::widgets::{self, Tone, space, transparent, with_alpha};

/// Status of one test case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestStatus {
    Passed,
    Failed,
    Skipped,
    Error,
}

impl TestStatus {
    pub fn tone(self) -> Tone {
        match self {
            TestStatus::Passed => Tone::Ok,
            TestStatus::Failed | TestStatus::Error => Tone::Err,
            TestStatus::Skipped => Tone::Neutral,
        }
    }

    pub fn is_failure(self) -> bool {
        matches!(self, TestStatus::Failed | TestStatus::Error)
    }

    /// Shape/character redundancy so status never relies on colour alone.
    pub fn glyph(self) -> &'static str {
        match self {
            TestStatus::Passed => "\u{2713}",
            TestStatus::Failed => "\u{00d7}",
            TestStatus::Skipped => "\u{2013}",
            TestStatus::Error => "!",
        }
    }

    pub fn color(self, tokens: &ThemeTokens) -> gpui::Rgba {
        self.tone().color(tokens)
    }
}

/// One row of the test result table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestCaseRow {
    pub id: String,
    pub name: String,
    pub status: TestStatus,
    pub duration: Option<String>,
    pub expected: Option<String>,
    pub actual: Option<String>,
    pub detail: Option<String>,
    pub line: Option<usize>,
}

impl TestCaseRow {
    pub fn new(id: impl Into<String>, name: impl Into<String>, status: TestStatus) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            status,
            duration: None,
            expected: None,
            actual: None,
            detail: None,
            line: None,
        }
    }

    pub fn passed(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self::new(id, name, TestStatus::Passed)
    }

    pub fn failed(
        id: impl Into<String>,
        name: impl Into<String>,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) -> Self {
        Self::new(id, name, TestStatus::Failed)
            .with_expected(expected)
            .with_actual(actual)
    }

    pub fn with_duration(mut self, duration: impl Into<String>) -> Self {
        self.duration = Some(duration.into());
        self
    }

    pub fn with_expected(mut self, expected: impl Into<String>) -> Self {
        self.expected = Some(expected.into());
        self
    }

    pub fn with_actual(mut self, actual: impl Into<String>) -> Self {
        self.actual = Some(actual.into());
        self
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn with_line(mut self, line: usize) -> Self {
        self.line = Some(line);
        self
    }

    /// True when both expected and actual are present and differ.
    pub fn is_mismatch(&self) -> bool {
        match (&self.expected, &self.actual) {
            (Some(expected), Some(actual)) => expected != actual,
            _ => false,
        }
    }
}

/// Aggregated counts for the header / footer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestSummary {
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub total: usize,
    pub duration: Option<String>,
}

impl TestSummary {
    pub fn from_rows(rows: &[TestCaseRow]) -> Self {
        let mut summary = Self {
            total: rows.len(),
            ..Self::default()
        };
        for row in rows {
            match row.status {
                TestStatus::Passed => summary.passed += 1,
                TestStatus::Failed | TestStatus::Error => summary.failed += 1,
                TestStatus::Skipped => summary.skipped += 1,
            }
        }
        summary
    }
}

/// Row filter for the result table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TestFilter {
    #[default]
    All,
    Failed,
    Passed,
}

/// Returns indices of rows matching `filter`.
pub fn filter_rows(rows: &[TestCaseRow], filter: TestFilter) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| match filter {
            TestFilter::All => true,
            TestFilter::Failed => row.status.is_failure(),
            TestFilter::Passed => row.status == TestStatus::Passed,
        })
        .map(|(index, _)| index)
        .collect()
}

/// Indices of failed / errored rows in definition order.
pub fn failure_indices(rows: &[TestCaseRow]) -> Vec<usize> {
    filter_rows(rows, TestFilter::Failed)
}

/// Next failing row after `current` (wraps around).
pub fn next_failure(rows: &[TestCaseRow], current: Option<usize>) -> Option<usize> {
    let failures = failure_indices(rows);
    if failures.is_empty() {
        return None;
    }
    let next = match current {
        None => failures[0],
        Some(current) => failures
            .iter()
            .copied()
            .find(|index| *index > current)
            .unwrap_or(failures[0]),
    };
    Some(next)
}

/// Previous failing row before `current` (wraps around).
pub fn prev_failure(rows: &[TestCaseRow], current: Option<usize>) -> Option<usize> {
    let failures = failure_indices(rows);
    if failures.is_empty() {
        return None;
    }
    let prev = match current {
        None => *failures.last().unwrap(),
        Some(current) => failures
            .iter()
            .rev()
            .copied()
            .find(|index| *index < current)
            .unwrap_or(*failures.last().unwrap()),
    };
    Some(prev)
}

/// Column widths derived from theme tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TestColumns {
    pub status: f32,
    pub id: f32,
    pub expected: f32,
    pub actual: f32,
    pub duration: f32,
}

const ID_COL_CONTROLS: f32 = 2.0;
const VALUE_COL_CONTROLS: f32 = 3.0;
const DURATION_COL_CONTROLS: f32 = 2.0;

pub fn column_widths(theme: &Theme) -> TestColumns {
    TestColumns {
        status: theme.layout.row,
        id: theme.layout.control * ID_COL_CONTROLS,
        expected: theme.layout.control * VALUE_COL_CONTROLS,
        actual: theme.layout.control * VALUE_COL_CONTROLS,
        duration: theme.layout.control * DURATION_COL_CONTROLS,
    }
}

/// Row height of the result table.
pub fn row_height(theme: &Theme) -> f32 {
    theme.layout.row
}

/// Labels for the test result view. `from_lang` fills the shared i18n keys;
/// callers override the remaining strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestLabels {
    pub title: String,
    pub empty: String,
    pub run_all: String,
    pub rerun_failed: String,
    pub passed: String,
    pub failed: String,
    pub skipped: String,
    pub expected: String,
    pub actual: String,
    pub description: String,
    pub duration: String,
    pub line: String,
    pub detail: String,
    pub status: String,
}

impl TestLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            title: t(lang, "toolbar.tests").to_owned(),
            empty: t(lang, "palette.empty").to_owned(),
            ..Self::default()
        }
    }
}

/// Props accepted by [`render`] / [`render_with_handlers`].
#[derive(Clone, Debug)]
pub struct TestsProps {
    pub id: String,
    pub rows: Vec<TestCaseRow>,
    pub selected: Option<usize>,
    pub filter: TestFilter,
    pub labels: TestLabels,
    pub summary: Option<TestSummary>,
    pub file_name: Option<String>,
}

impl Default for TestsProps {
    fn default() -> Self {
        Self {
            id: "tests".to_owned(),
            rows: Vec::new(),
            selected: None,
            filter: TestFilter::All,
            labels: TestLabels::default(),
            summary: None,
            file_name: None,
        }
    }
}

/// Emitted when a result row is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowClicked {
    pub index: usize,
}

/// Emitted when "run all" is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunAllClicked;

/// Emitted when "rerun failed" is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RerunFailedClicked;

/// Optional callbacks for the test result view.
#[derive(Clone, Default)]
pub struct TestsHandlers {
    pub on_row: Option<Handler<RowClicked>>,
    pub on_run_all: Option<Handler<RunAllClicked>>,
    pub on_rerun_failed: Option<Handler<RerunFailedClicked>>,
}

/// Renders the test result table without callbacks.
pub fn render(theme: &Theme, props: &TestsProps) -> Div {
    render_with_handlers(theme, props, TestsHandlers::default())
}

/// Renders the test result table with optional callbacks.
pub fn render_with_handlers(theme: &Theme, props: &TestsProps, handlers: TestsHandlers) -> Div {
    let tokens = &theme.tokens;
    let summary = props
        .summary
        .clone()
        .unwrap_or_else(|| TestSummary::from_rows(&props.rows));
    let mut root = div()
        .flex()
        .flex_col()
        .size_full()
        .bg(tokens.bg)
        .text_color(tokens.ink)
        .child(render_header(theme, props, &summary, &handlers));
    if props.rows.is_empty() {
        return root.child(div().flex_1().flex().items_center().justify_center().child(
            widgets::empty_state(theme, props.labels.empty.clone(), None),
        ));
    }
    root = root.child(render_table(theme, props, &handlers));
    if let Some(selected) = props.selected
        && let Some(row) = props.rows.get(selected)
    {
        root = root.child(render_detail(theme, row, &props.labels));
    }
    root
}

fn render_header(
    theme: &Theme,
    props: &TestsProps,
    summary: &TestSummary,
    handlers: &TestsHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let mut left = div()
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
                .child(labels.title.clone()),
        );
    if let Some(file) = &props.file_name {
        left = left.child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .truncate()
                .child(file.clone()),
        );
    }

    let mut actions = div().flex().flex_row().items_center().gap(px(space::S2));
    if !labels.run_all.is_empty() {
        let mut button = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("{}-run-all", props.id))),
            format!("\u{25b6} {}", labels.run_all),
            widgets::ButtonVariant::Primary,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        );
        if let Some(callback) = &handlers.on_run_all {
            let callback = callback.clone();
            button = button.on_click(move |_, window, cx| callback(&RunAllClicked, window, cx));
        }
        actions = actions.child(button);
    }
    if !labels.rerun_failed.is_empty() {
        let mut button = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("{}-rerun-failed", props.id))),
            labels.rerun_failed.clone(),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        );
        if let Some(callback) = &handlers.on_rerun_failed {
            let callback = callback.clone();
            button =
                button.on_click(move |_, window, cx| callback(&RerunFailedClicked, window, cx));
        }
        actions = actions.child(button);
    }

    let mut summary_row = div().flex().flex_row().items_center().gap(px(space::S2));
    summary_row = summary_row.child(widgets::status_badge(
        theme,
        format!("{} {}", summary.passed, labels.passed),
        Tone::Ok,
    ));
    summary_row = summary_row.child(widgets::status_badge(
        theme,
        format!("{} {}", summary.failed, labels.failed),
        Tone::Err,
    ));
    if summary.skipped > 0 {
        summary_row = summary_row.child(widgets::status_badge(
            theme,
            format!("{} {}", summary.skipped, labels.skipped),
            Tone::Neutral,
        ));
    }
    if let Some(duration) = &summary.duration {
        summary_row = summary_row.child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(duration.clone()),
        );
    }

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
        .child(actions)
        .child(summary_row)
}

fn render_table(theme: &Theme, props: &TestsProps, handlers: &TestsHandlers) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let cols = column_widths(theme);
    let row_h = row_height(theme);
    let header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S2))
        .h(px(row_h))
        .px(px(space::S3))
        .bg(tokens.surface)
        .border_b_1()
        .border_color(tokens.line)
        .text_size(px(theme.sizes.xs))
        .text_color(tokens.ink2)
        .child(
            div()
                .w(px(cols.status))
                .flex_shrink_0()
                .child(labels.status.clone()),
        )
        .child(
            div()
                .w(px(cols.id))
                .flex_shrink_0()
                .child(labels.description.clone()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .child(labels.description.clone()),
        )
        .child(
            div()
                .w(px(cols.expected))
                .flex_shrink_0()
                .child(labels.expected.clone()),
        )
        .child(
            div()
                .w(px(cols.actual))
                .flex_shrink_0()
                .child(labels.actual.clone()),
        )
        .child(
            div()
                .w(px(cols.duration))
                .flex_shrink_0()
                .text_right()
                .child(labels.duration.clone()),
        );

    let mut list = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-rows",
            props.id
        ))))
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll();
    for index in filter_rows(&props.rows, props.filter) {
        let row = &props.rows[index];
        let selected = props.selected == Some(index);
        let clear = transparent(tokens.surface);
        let bg = if selected {
            tokens.accent_soft
        } else if row.status.is_failure() {
            with_alpha(tokens.err, 0.06)
        } else {
            clear
        };
        let status_color = row.status.color(tokens);
        let status_label = match row.status {
            TestStatus::Passed => labels.passed.clone(),
            TestStatus::Failed | TestStatus::Error => labels.failed.clone(),
            TestStatus::Skipped => labels.skipped.clone(),
        };
        let mismatch = row.is_mismatch();
        let mut row_el = div()
            .id(ElementId::named_usize(
                SharedString::from(format!("{}-row", props.id)),
                index,
            ))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .h(px(row_h))
            .px(px(space::S3))
            .bg(bg)
            .border_l_2()
            .border_color(if selected { tokens.accent } else { clear })
            .cursor_pointer()
            .hover(|style| style.bg(tokens.hover))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S1))
                    .w(px(cols.status))
                    .flex_shrink_0()
                    .text_size(px(theme.sizes.xs))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(status_color)
                    .child(row.status.glyph().to_owned())
                    .when(!status_label.is_empty(), |el| {
                        el.child(div().truncate().child(status_label))
                    }),
            )
            .child(
                div()
                    .w(px(cols.id))
                    .flex_shrink_0()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .truncate()
                    .child(row.id.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .text_size(px(theme.sizes.sm))
                    .text_color(tokens.ink)
                    .truncate()
                    .child(row.name.clone()),
            )
            .child(
                div()
                    .w(px(cols.expected))
                    .flex_shrink_0()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink2)
                    .truncate()
                    .child(row.expected.clone().unwrap_or_default()),
            )
            .child(
                div()
                    .w(px(cols.actual))
                    .flex_shrink_0()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(if mismatch { tokens.err } else { tokens.ink })
                    .truncate()
                    .child(row.actual.clone().unwrap_or_default()),
            )
            .child(
                div()
                    .w(px(cols.duration))
                    .flex_shrink_0()
                    .text_right()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .truncate()
                    .child(row.duration.clone().unwrap_or_default()),
            );
        if let Some(callback) = &handlers.on_row {
            let callback = callback.clone();
            row_el = row_el.on_click(move |_, window, cx| {
                callback(&RowClicked { index }, window, cx);
            });
        }
        list = list.child(div().border_b_1().border_color(tokens.line).child(row_el));
    }

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .child(header)
        .child(list)
}

fn render_detail(theme: &Theme, row: &TestCaseRow, labels: &TestLabels) -> Div {
    let tokens = &theme.tokens;
    let status_color = row.status.color(tokens);
    let mismatch = row.is_mismatch();
    let mut title = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(row.id.clone()),
        )
        .child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink)
                .child(row.name.clone()),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S1))
                .text_size(px(theme.sizes.xs))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(status_color)
                .child(row.status.glyph().to_owned()),
        );

    let mut body = div().flex().flex_col().gap(px(space::S1));
    if let Some(detail) = &row.detail {
        body = body.child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink2)
                .child(detail.clone()),
        );
    }
    if let Some(line) = row.line {
        body = body.child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(format!("{} {line}", labels.line)),
        );
    }

    let mut comparisons = div().flex().flex_row().items_stretch().gap(px(space::S3));
    if row.expected.is_some() || row.actual.is_some() {
        comparisons = comparisons
            .child(comparison_card(
                theme,
                &labels.expected,
                row.expected.as_deref().unwrap_or(""),
                tokens.ink,
            ))
            .child(comparison_card(
                theme,
                &labels.actual,
                row.actual.as_deref().unwrap_or(""),
                if mismatch { tokens.err } else { tokens.ok },
            ));
    }
    if row.expected.is_some() || row.actual.is_some() {
        body = body.child(comparisons);
    }
    if let Some(duration) = &row.duration {
        title = title.child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(duration.clone()),
        );
    }

    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .gap(px(space::S2))
        .px(px(space::S3))
        .py(px(space::S2))
        .bg(tokens.surface)
        .border_t_1()
        .border_color(tokens.line)
        .child(title)
        .child(body)
}

fn comparison_card(theme: &Theme, label: &str, value: &str, value_color: gpui::Rgba) -> Div {
    let tokens = &theme.tokens;
    div()
        .flex()
        .flex_col()
        .gap(px(space::S0))
        .flex_1()
        .min_w(px(0.))
        .px(px(space::S2))
        .py(px(space::S1))
        .rounded(px(theme.radii.sm))
        .bg(tokens.raised)
        .border_1()
        .border_color(tokens.line)
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink2)
                .child(label.to_owned()),
        )
        .child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.sm))
                .text_color(value_color)
                .truncate()
                .child(value.to_owned()),
        )
}

#[cfg(test)]
mod unit_tests {
    use super::*;
    use crate::tokens::ThemeId;

    fn sample_rows() -> Vec<TestCaseRow> {
        vec![
            TestCaseRow::passed("tc_001", "reset").with_duration("0.04 s"),
            TestCaseRow::passed("tc_002", "count 0->1").with_duration("0.03 s"),
            TestCaseRow::failed("tc_003", "carry RCO", "1", "0")
                .with_duration("0.06 s")
                .with_detail("expected pulse missing")
                .with_line(42),
            TestCaseRow::new("tc_004", "skipped case", TestStatus::Skipped),
            TestCaseRow::new("tc_005", "error case", TestStatus::Error),
        ]
    }

    #[test]
    fn summary_counts_statuses() {
        let rows = sample_rows();
        let summary = TestSummary::from_rows(&rows);
        assert_eq!(summary.total, 5);
        assert_eq!(summary.passed, 2);
        assert_eq!(summary.failed, 2);
        assert_eq!(summary.skipped, 1);
        assert_eq!(summary.duration, None);
    }

    #[test]
    fn filters_and_failure_navigation() {
        let rows = sample_rows();
        assert_eq!(filter_rows(&rows, TestFilter::All), vec![0, 1, 2, 3, 4]);
        assert_eq!(filter_rows(&rows, TestFilter::Failed), vec![2, 4]);
        assert_eq!(filter_rows(&rows, TestFilter::Passed), vec![0, 1]);
        assert_eq!(failure_indices(&rows), vec![2, 4]);
        assert_eq!(next_failure(&rows, None), Some(2));
        assert_eq!(next_failure(&rows, Some(2)), Some(4));
        assert_eq!(next_failure(&rows, Some(4)), Some(2));
        assert_eq!(prev_failure(&rows, Some(4)), Some(2));
        assert_eq!(prev_failure(&rows, Some(2)), Some(4));
        assert_eq!(prev_failure(&rows, None), Some(4));
        let all_pass = vec![TestCaseRow::passed("a", "ok")];
        assert_eq!(next_failure(&all_pass, None), None);
        assert_eq!(prev_failure(&all_pass, None), None);
    }

    #[test]
    fn mismatch_detection() {
        let failed = TestCaseRow::failed("a", "b", "1", "0");
        assert!(failed.is_mismatch());
        let same = TestCaseRow::failed("a", "b", "1", "1");
        assert!(!same.is_mismatch());
        let missing = TestCaseRow::new("a", "b", TestStatus::Failed);
        assert!(!missing.is_mismatch());
    }

    #[test]
    fn status_tone_and_glyph_are_redundant() {
        let t = Theme::from_id(ThemeId::ClearDark);
        assert_eq!(TestStatus::Passed.tone(), Tone::Ok);
        assert_eq!(TestStatus::Failed.tone(), Tone::Err);
        assert_eq!(TestStatus::Error.tone(), Tone::Err);
        assert_eq!(TestStatus::Skipped.tone(), Tone::Neutral);
        assert!(TestStatus::Failed.is_failure());
        assert!(TestStatus::Error.is_failure());
        assert!(!TestStatus::Passed.is_failure());
        assert!(!TestStatus::Skipped.is_failure());
        assert_eq!(TestStatus::Passed.color(&t.tokens), t.tokens.ok);
        assert_eq!(TestStatus::Failed.color(&t.tokens), t.tokens.err);
        assert_ne!(TestStatus::Passed.glyph(), TestStatus::Failed.glyph());
        assert_ne!(TestStatus::Skipped.glyph(), TestStatus::Failed.glyph());
    }

    #[test]
    fn column_widths_and_row_height_derive_from_theme() {
        let t = Theme::from_id(ThemeId::Inkline);
        let cols = column_widths(&t);
        assert_eq!(cols.status, t.layout.row);
        assert_eq!(cols.id, t.layout.control * 2.0);
        assert_eq!(cols.expected, t.layout.control * 3.0);
        assert_eq!(cols.actual, cols.expected);
        assert_eq!(cols.duration, t.layout.control * 2.0);
        assert_eq!(row_height(&t), t.layout.row);
    }

    #[test]
    fn labels_use_i18n_defaults() {
        let zh = TestLabels::from_lang(Language::Zh);
        assert_eq!(zh.title, t(Language::Zh, "toolbar.tests"));
        assert_eq!(zh.empty, t(Language::Zh, "palette.empty"));
        let en = TestLabels::from_lang(Language::En);
        assert_eq!(en.title, t(Language::En, "toolbar.tests"));
    }
}
