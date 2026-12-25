//! Command palette (`Ctrl+K`) state and row builder.
//!
//! Rows are grouped into **Elements** (built-in elements and library
//! circuits), **Commands** and **Recent Files**. With an empty query the
//! palette shows a short curated list; typing ranks each group by fuzzy
//! score. Navigation wraps, `Enter` executes the selected row and `Esc`
//! closes the overlay.

use digital_ui::Language;

use crate::commands::{CommandId, palette_commands};
use crate::library::{Builtin, LibraryCircuit, search_builtins, search_circuits};

const EMPTY_ELEMENT_ROWS: usize = 8;
const EMPTY_COMMAND_ROWS: usize = 10;
const MAX_GROUP_ROWS: usize = 8;
const MAX_RECENT_ROWS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteGroup {
    Elements,
    Commands,
    Recent,
}

impl PaletteGroup {
    pub fn label_key(self) -> &'static str {
        match self {
            PaletteGroup::Elements => "palette.elements",
            PaletteGroup::Commands => "palette.commands",
            PaletteGroup::Recent => "palette.recent",
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        digital_ui::t(lang, self.label_key())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PaletteAction {
    Command(CommandId),
    /// Place a built-in element (`elementName`).
    PlaceBuiltin(&'static str),
    /// Place a `.dig` library circuit (`elementName` = relative path).
    PlaceCircuit {
        element_name: String,
        display_name: String,
    },
    /// Open a recent file by absolute path.
    OpenRecent(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaletteRow {
    pub group: PaletteGroup,
    pub label: String,
    /// Secondary text: category, keyword hint or file path.
    pub detail: String,
    /// Shortcut chip shown at the right edge, if any.
    pub shortcut: String,
    pub action: PaletteAction,
    pub score: i32,
}

fn builtin_row(lang: Language, b: &'static Builtin, score: i32) -> PaletteRow {
    PaletteRow {
        group: PaletteGroup::Elements,
        label: b.label.to_string(),
        detail: b.category.label(lang).to_string(),
        shortcut: String::new(),
        action: PaletteAction::PlaceBuiltin(b.element_name),
        score,
    }
}

fn circuit_row(c: &LibraryCircuit, score: i32) -> PaletteRow {
    PaletteRow {
        group: PaletteGroup::Elements,
        label: c.display_name.clone(),
        detail: c.element_name.clone(),
        shortcut: String::new(),
        action: PaletteAction::PlaceCircuit {
            element_name: c.element_name.clone(),
            display_name: c.display_name.clone(),
        },
        score,
    }
}

fn file_stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.strip_suffix(".dig").unwrap_or(name).to_string()
}

fn recent_row(path: &str, score: i32) -> PaletteRow {
    PaletteRow {
        group: PaletteGroup::Recent,
        label: file_stem(path),
        detail: path.to_string(),
        shortcut: String::new(),
        action: PaletteAction::OpenRecent(path.to_string()),
        score,
    }
}

/// Builds the visible palette rows for `query`. Group order is always
/// Elements → Commands → Recent Files; renderers draw a section header
/// whenever `row.group` changes.
pub fn build_rows(
    lang: Language,
    query: &str,
    circuits: &[LibraryCircuit],
    recent_files: &[String],
) -> Vec<PaletteRow> {
    let q = query.trim();
    let mut rows = Vec::new();
    if q.is_empty() {
        for (_, b) in search_builtins("").into_iter().take(EMPTY_ELEMENT_ROWS) {
            rows.push(builtin_row(lang, b, 0));
        }
        for item in palette_commands(lang, "")
            .into_iter()
            .take(EMPTY_COMMAND_ROWS)
        {
            rows.push(PaletteRow {
                group: PaletteGroup::Commands,
                label: item.label,
                detail: String::new(),
                shortcut: item.hint,
                action: PaletteAction::Command(item.id),
                score: item.score,
            });
        }
        for path in recent_files.iter().take(MAX_RECENT_ROWS) {
            rows.push(recent_row(path, 0));
        }
        return rows;
    }

    // Elements: built-ins first, then library circuits, limited together.
    let builtin_hits = search_builtins(q);
    let mut element_rows: Vec<PaletteRow> = Vec::new();
    for (score, b) in builtin_hits.into_iter().take(MAX_GROUP_ROWS) {
        element_rows.push(builtin_row(lang, b, score));
    }
    if element_rows.len() < MAX_GROUP_ROWS {
        let remaining = MAX_GROUP_ROWS - element_rows.len();
        for (score, idx) in search_circuits(q, circuits).into_iter().take(remaining) {
            element_rows.push(circuit_row(&circuits[idx], score));
        }
    }
    // Blend: stable sort by score within the element group.
    element_rows.sort_by_key(|a| std::cmp::Reverse(a.score));

    let command_rows: Vec<PaletteRow> = palette_commands(lang, q)
        .into_iter()
        .take(MAX_GROUP_ROWS)
        .map(|item| PaletteRow {
            group: PaletteGroup::Commands,
            label: item.label,
            detail: String::new(),
            shortcut: item.hint,
            action: PaletteAction::Command(item.id),
            score: item.score,
        })
        .collect();

    let mut recent_rows: Vec<PaletteRow> = recent_files
        .iter()
        .filter_map(|path| {
            let stem = file_stem(path);
            let score = crate::commands::fuzzy_score(q, &stem)
                .or_else(|| crate::commands::fuzzy_score(q, path))?;
            Some(recent_row(path, score))
        })
        .collect();
    recent_rows.sort_by_key(|a| std::cmp::Reverse(a.score));
    recent_rows.truncate(MAX_RECENT_ROWS);

    rows.extend(order_groups_by_score(
        element_rows,
        command_rows,
        recent_rows,
    ));
    rows
}

/// Orders the three result groups for a non-empty query: the group holding the
/// best-scoring row comes first (ties keep Elements → Commands → Recent), so a
/// command whose label matches the query is not buried under element help-text
/// hits.
fn order_groups_by_score(
    element_rows: Vec<PaletteRow>,
    command_rows: Vec<PaletteRow>,
    recent_rows: Vec<PaletteRow>,
) -> Vec<PaletteRow> {
    let best = |rows: &[PaletteRow]| rows.iter().map(|r| r.score).max().unwrap_or(i32::MIN);
    let mut groups: Vec<(i32, u8, Vec<PaletteRow>)> = Vec::new();
    for (order, rows) in [(0u8, element_rows), (1u8, command_rows), (2u8, recent_rows)] {
        if !rows.is_empty() {
            let score = best(&rows);
            groups.push((score, order, rows));
        }
    }
    groups.sort_by_key(|(score, order, _)| (std::cmp::Reverse(*score), *order));
    let mut out = Vec::new();
    for (_, _, rows) in groups {
        out.extend(rows);
    }
    out
}

/// A `.dig` circuit query that matches by exact substring ranks above a pure
/// subsequence match. Kept separate from `library::search_circuits` so the
/// library panel and the palette can tune ranking independently.
pub fn palette_circuits(query: &str, circuits: &[LibraryCircuit]) -> Vec<(i32, usize)> {
    let q = query.trim().to_lowercase();
    let mut hits: Vec<(i32, usize)> = Vec::new();
    for (i, c) in circuits.iter().enumerate() {
        let name = c.display_name.to_lowercase();
        let mut best: Option<i32> = None;
        if !q.is_empty() && name.contains(&q) {
            let pos = name.find(&q).unwrap_or(0) as i32;
            best = Some(40 - pos);
        }
        for text in [c.display_name.as_str(), c.element_name.as_str()] {
            if let Some(score) = crate::commands::fuzzy_score(query, text) {
                best = Some(best.map_or(score, |b| b.max(score)));
            }
        }
        if let Some(score) = best {
            hits.push((score, i));
        }
    }
    if !query.trim().is_empty() {
        hits.sort_by_key(|a| std::cmp::Reverse(a.0));
    }
    hits
}

#[derive(Clone, Debug, Default)]
pub struct PaletteState {
    pub open: bool,
    pub query: String,
    pub selected: usize,
}

impl PaletteState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn show(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.selected = 0;
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.selected = 0;
    }

    /// Keeps the highlight inside the current result list after the rows
    /// changed (new query, library rescanned, ...).
    pub fn clamp(&mut self, len: usize) {
        if len == 0 {
            self.selected = 0;
        } else if self.selected >= len {
            self.selected = len - 1;
        }
    }

    pub fn move_up(&mut self, len: usize) {
        if len == 0 {
            self.selected = 0;
        } else {
            self.selected = (self.selected + len - 1) % len;
        }
    }

    pub fn move_down(&mut self, len: usize) {
        if len == 0 {
            self.selected = 0;
        } else {
            self.selected = (self.selected + 1) % len;
        }
    }

    /// Action of the highlighted row, if any.
    pub fn selected_action(&self, rows: &[PaletteRow]) -> Option<PaletteAction> {
        rows.get(self.selected).map(|r| r.action.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Category;

    const CIRCUITS: &[(&str, &str)] = &[
        ("74xx/74HC161.dig", "74HC161"),
        ("74xx/74HC4511.dig", "74HC4511"),
        ("misc/Adder.dig", "Adder"),
    ];

    fn sample_circuits() -> Vec<LibraryCircuit> {
        CIRCUITS
            .iter()
            .map(|(rel, name)| LibraryCircuit {
                element_name: (*rel).to_string(),
                display_name: (*name).to_string(),
                path: std::path::PathBuf::from(*rel),
            })
            .collect()
    }

    #[test]
    fn empty_query_shows_three_groups_in_order() {
        let rows = build_rows(
            Language::Zh,
            "",
            &sample_circuits(),
            &["C:/work/FullAdder.dig".to_string()],
        );
        assert_eq!(
            rows.iter()
                .filter(|r| r.group == PaletteGroup::Elements)
                .count(),
            8
        );
        assert_eq!(
            rows.iter()
                .filter(|r| r.group == PaletteGroup::Commands)
                .count(),
            10
        );
        assert_eq!(
            rows.iter()
                .filter(|r| r.group == PaletteGroup::Recent)
                .count(),
            1
        );
        let groups: Vec<PaletteGroup> = rows.iter().map(|r| r.group).collect();
        let first_cmd = groups
            .iter()
            .position(|g| *g == PaletteGroup::Commands)
            .unwrap();
        let first_recent = groups
            .iter()
            .position(|g| *g == PaletteGroup::Recent)
            .unwrap();
        assert!(first_cmd > 0 && first_recent > first_cmd);
        assert!(first_cmd >= 8);
        assert_eq!(rows[first_recent].label, "FullAdder");
        assert_eq!(
            rows[first_recent].action,
            PaletteAction::OpenRecent("C:/work/FullAdder.dig".into())
        );
        assert!(Category::Gates.label(Language::Zh).len() > 1);
    }

    #[test]
    fn typing_matches_commands_and_shortcuts() {
        let rows = build_rows(Language::En, "undo", &[], &[]);
        assert!(!rows.is_empty());
        assert_eq!(rows[0].group, PaletteGroup::Commands);
        assert_eq!(rows[0].action, PaletteAction::Command(CommandId::Undo));
        assert_eq!(rows[0].shortcut, "Ctrl+Z");
    }

    #[test]
    fn command_group_ranks_first_when_a_command_matches_best() {
        let rows = build_rows(Language::En, "truth", &[], &[]);
        assert!(!rows.is_empty());
        assert_eq!(rows[0].group, PaletteGroup::Commands);
        assert!(rows.iter().any(|r| {
            r.group == PaletteGroup::Commands
                && r.action == PaletteAction::Command(CommandId::TruthTable)
        }));
        let first_element = rows
            .iter()
            .position(|r| r.group == PaletteGroup::Elements)
            .unwrap_or(rows.len());
        let truth_cmd = rows
            .iter()
            .position(|r| r.action == PaletteAction::Command(CommandId::TruthTable))
            .unwrap();
        assert!(truth_cmd < first_element);
        // Element queries still rank elements first.
        let rows = build_rows(Language::En, "xor", &[], &[]);
        assert_eq!(rows[0].group, PaletteGroup::Elements);
    }

    #[test]
    fn typing_matches_library_circuits_and_builtins() {
        let rows = build_rows(Language::Zh, "74hc16", &sample_circuits(), &[]);
        let hit = rows
            .iter()
            .find(|r| matches!(&r.action, PaletteAction::PlaceCircuit { display_name, .. } if display_name == "74HC161"))
            .expect("74HC161 circuit is listed");
        assert_eq!(hit.group, PaletteGroup::Elements);
        let rows = build_rows(Language::En, "xor", &[], &[]);
        assert!(rows.iter().any(|r| {
            matches!(&r.action, PaletteAction::PlaceBuiltin(name) if name.contains("XOr") || name.contains("Or"))
        }));
    }

    #[test]
    fn typing_matches_recent_files() {
        let rows = build_rows(
            Language::En,
            "adder",
            &[],
            &[
                "C:/work/FullAdder.dig".to_string(),
                "C:/work/Counter.dig".to_string(),
            ],
        );
        let recents: Vec<&PaletteRow> = rows
            .iter()
            .filter(|r| r.group == PaletteGroup::Recent)
            .collect();
        assert_eq!(recents.len(), 1);
        assert_eq!(recents[0].label, "FullAdder");
    }

    #[test]
    fn selection_wraps_clamps_and_resolves_action() {
        let mut state = PaletteState::new();
        state.show();
        assert!(state.open && state.query.is_empty());
        let rows = build_rows(Language::En, "", &[], &[]);
        let n = rows.len();
        state.move_up(n);
        assert_eq!(state.selected, n - 1);
        state.move_down(n);
        assert_eq!(state.selected, 0);
        state.move_down(n);
        assert_eq!(state.selected_action(&rows), Some(rows[1].action.clone()));
        state.set_query("zoom");
        assert_eq!(state.selected, 0);
        let rows = build_rows(Language::En, "zoom", &[], &[]);
        state.clamp(rows.len());
        assert!(state.selected < rows.len());
        state.clamp(0);
        assert_eq!(state.selected, 0);
        assert_eq!(state.selected_action(&[]), None);
        state.close();
        assert!(!state.open);
        assert!(state.query.is_empty());
    }

    #[test]
    fn palette_circuit_ranking_prefers_contiguous_matches() {
        let circuits = vec![
            LibraryCircuit {
                element_name: "74xx/74HC16.dig".to_string(),
                display_name: "74HC16".to_string(),
                path: std::path::PathBuf::from("74xx/74HC16.dig"),
            },
            LibraryCircuit {
                element_name: "74xx/74HC4516.dig".to_string(),
                display_name: "74HC4516".to_string(),
                path: std::path::PathBuf::from("74xx/74HC4516.dig"),
            },
        ];
        let hits = palette_circuits("74hc16", &circuits);
        assert_eq!(hits[0].1, 0);
        assert!(hits.iter().any(|(_, i)| *i == 1));
    }
}
