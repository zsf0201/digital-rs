//! Offline help centre (SUP-12 / COMP-14).
//!
//! All help content is generated at build time from the parity data
//! (`docs/parity/components.csv`, `shortcuts.md`, `cli.md`, `test-corpus.md`
//! and the migrated `lang_*.xml` table) into `help_data/help.json` and
//! embedded in the binary. Opening the help centre therefore never touches
//! the disk or spawns a browser.
//!
//! The module provides:
//! * structured entries (`HelpEntry`) for 241 components, shortcuts, CLI
//!   subcommands, the test-vector language, error messages and topics;
//! * a full-text index with English/Chinese tokenisation, aliases, prefix,
//!   substring and fuzzy matching (`search`, `search_first`);
//! * context help lookup (`context_help`, `component`, `help_for_dialog`,
//!   `help_for_view`, `help_for_key`, `help_for_error`, `help_for_cli_exit`).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::Deserialize;

use crate::i18n::LangCode;

const HELP_JSON: &str = include_str!("help_data/help.json");
const HELP_INDEX: &[u8] = include_bytes!("help_data/help_index.bin");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelpKind {
    Component,
    Shortcut,
    Cli,
    TestVector,
    Error,
    Topic,
}

#[derive(Clone, Debug, Deserialize)]
pub struct HelpPin {
    pub name: String,
    pub desc_en: String,
    pub desc_zh: String,
}

impl HelpPin {
    pub fn desc(&self, lang: LangCode) -> &str {
        match lang {
            LangCode::Zh => &self.desc_zh,
            _ => &self.desc_en,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct HelpEntry {
    pub id: String,
    pub kind: HelpKind,
    pub name: String,
    pub title_en: String,
    pub title_zh: String,
    pub body_en: String,
    pub body_zh: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub pins: Vec<HelpPin>,
    #[serde(default)]
    pub category_en: String,
    #[serde(default)]
    pub category_zh: String,
    #[serde(default)]
    pub examples: Vec<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub keys: Vec<String>,
}

impl HelpEntry {
    pub fn title(&self, lang: LangCode) -> &str {
        match lang {
            LangCode::Zh => &self.title_zh,
            _ => &self.title_en,
        }
    }

    pub fn body(&self, lang: LangCode) -> &str {
        match lang {
            LangCode::Zh => &self.body_zh,
            _ => &self.body_en,
        }
    }

    pub fn category(&self, lang: LangCode) -> &str {
        match lang {
            LangCode::Zh => &self.category_zh,
            _ => &self.category_en,
        }
    }

    pub fn is_component(&self) -> bool {
        self.kind == HelpKind::Component
    }

    /// Built-in example links (`digital-rs://example/<relative path>`).
    pub fn example_links(&self) -> Vec<String> {
        self.examples
            .iter()
            .map(|p| format!("digital-rs://example/{p}"))
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub entry: &'static HelpEntry,
    pub score: i32,
}

#[derive(Deserialize)]
struct RawHelp {
    #[allow(dead_code)]
    version: u32,
    entries: Vec<HelpEntry>,
}

pub struct HelpData {
    entries: Vec<HelpEntry>,
    by_id: HashMap<String, usize>,
    by_name: HashMap<String, usize>,
    by_key: HashMap<String, usize>,
    index: TokenIndex,
    component_count: usize,
}

static HELP: OnceLock<HelpData> = OnceLock::new();

/// Returns the lazily loaded, embedded help data (parsed and indexed once).
pub fn help_data() -> &'static HelpData {
    HELP.get_or_init(load_help)
}

fn load_help() -> HelpData {
    let raw: RawHelp = serde_json::from_str(HELP_JSON).expect("embedded help data is valid JSON");
    HelpData::from_entries(raw.entries)
}

/// Read-only view over the precomputed inverted index (`help_index.bin`).
///
/// The blob is sorted by token bytes and embedded in the binary, so opening
/// the help centre does not tokenise or allocate the index at runtime.
struct TokenIndex {
    data: &'static [u8],
    count: usize,
}

impl TokenIndex {
    fn new(data: &'static [u8]) -> Self {
        assert!(
            data.len() >= 12 && &data[..4] == b"DRHI" && read_u32(data, 4) == 1,
            "invalid embedded help index"
        );
        let count = read_u32(data, 8) as usize;
        assert!(
            data.len() >= 12 + 4 * (count + 1),
            "truncated embedded help index"
        );
        Self { data, count }
    }

    fn offset(&self, i: usize) -> usize {
        read_u32(self.data, 12 + i * 4) as usize
    }

    fn token_at(&self, i: usize) -> &'static str {
        let off = self.offset(i);
        let len = read_u16(self.data, off) as usize;
        std::str::from_utf8(&self.data[off + 2..off + 2 + len]).expect("help index token is utf-8")
    }

    fn postings_at(&self, i: usize) -> &'static [u8] {
        let off = self.offset(i);
        let len = read_u16(self.data, off) as usize;
        let count_off = off + 2 + len;
        let count = read_u32(self.data, count_off) as usize;
        &self.data[count_off + 4..count_off + 4 + count * 4]
    }

    fn postings(&self, i: usize) -> impl Iterator<Item = u32> + '_ {
        self.postings_at(i)
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
    }

    fn find(&self, token: &str) -> Option<usize> {
        let mut lo = 0usize;
        let mut hi = self.count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.token_at(mid).cmp(token) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(mid),
            }
        }
        None
    }

    fn lower_bound(&self, token: &str) -> usize {
        let mut lo = 0usize;
        let mut hi = self.count;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.token_at(mid) < token {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    fn prefix_range(&self, prefix: &str) -> std::ops::Range<usize> {
        let start = self.lower_bound(prefix);
        let mut end = start;
        while end < self.count && self.token_at(end).starts_with(prefix) {
            end += 1;
        }
        start..end
    }

    fn contains(&self, token: &str, entry: usize) -> bool {
        let Some(i) = self.find(token) else {
            return false;
        };
        let postings = self.postings_at(i);
        let mut lo = 0usize;
        let mut hi = postings.len() / 4;
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let value = read_u32(postings, mid * 4) as usize;
            match value.cmp(&entry) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return true,
            }
        }
        false
    }
}

fn read_u16(data: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([data[off], data[off + 1]])
}

fn read_u32(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

impl HelpData {
    fn from_entries(entries: Vec<HelpEntry>) -> Self {
        let mut by_id = HashMap::with_capacity(entries.len());
        let mut by_name: HashMap<String, usize> = HashMap::with_capacity(entries.len() * 4);
        let mut by_key = HashMap::new();
        let mut component_count = 0usize;

        for (idx, entry) in entries.iter().enumerate() {
            by_id.insert(entry.id.clone(), idx);
            if entry.kind == HelpKind::Component {
                component_count += 1;
            }
            for key in &entry.keys {
                by_key.entry(key.clone()).or_insert(idx);
            }
            for alias in std::iter::once(&entry.name)
                .chain(entry.aliases.iter())
                .chain(std::iter::once(&entry.title_en))
                .chain(std::iter::once(&entry.title_zh))
            {
                let lower = alias.trim().to_lowercase();
                if !lower.is_empty() {
                    by_name.entry(lower).or_insert(idx);
                }
            }
        }

        HelpData {
            entries,
            by_id,
            by_name,
            by_key,
            index: TokenIndex::new(HELP_INDEX),
            component_count,
        }
    }

    pub fn entries(&self) -> &[HelpEntry] {
        &self.entries
    }

    pub fn entry(&self, id: &str) -> Option<&HelpEntry> {
        self.by_id.get(id).map(|&i| &self.entries[i])
    }

    pub fn component_count(&self) -> usize {
        self.component_count
    }

    /// Looks up a component by element name (exact, case-insensitive) or alias.
    pub fn component(&self, name: &str) -> Option<&HelpEntry> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(entry) = self.entry(&format!("component:{trimmed}")) {
            return Some(entry);
        }
        let lower = trimmed.to_lowercase();
        if let Some(&idx) = self.by_name.get(&lower)
            && self.entries[idx].kind == HelpKind::Component
        {
            return Some(&self.entries[idx]);
        }
        for entry in &self.entries {
            if entry.kind != HelpKind::Component {
                continue;
            }
            if entry.name.eq_ignore_ascii_case(trimmed)
                || entry
                    .aliases
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(trimmed))
            {
                return Some(entry);
            }
        }
        None
    }

    /// Full-text search returning `(entry, score)` sorted by descending score.
    pub fn search(&self, query: &str, lang: LangCode) -> Vec<(&HelpEntry, i32)> {
        let q = normalize(query);
        if q.is_empty() {
            return Vec::new();
        }
        let q_tokens = tokenize(&q);
        let mut candidates: HashSet<usize> = HashSet::new();

        for tok in &q_tokens {
            if let Some(i) = self.index.find(tok) {
                candidates.extend(self.index.postings(i).map(|i| i as usize));
            }
        }
        let ascii_tokens: Vec<&String> = q_tokens
            .iter()
            .filter(|t| t.is_ascii() && t.len() >= 2)
            .collect();
        if !ascii_tokens.is_empty() {
            for tok in &ascii_tokens {
                for i in self.index.prefix_range(tok) {
                    if self.index.token_at(i).is_ascii() {
                        candidates.extend(self.index.postings(i).map(|i| i as usize));
                    }
                }
            }
        }
        for (idx, entry) in self.entries.iter().enumerate() {
            if candidates.contains(&idx) {
                continue;
            }
            let hit = contains_query_ci(&entry.name, &q)
                || contains_query_ci(&entry.title_en, &q)
                || contains_query_ci(&entry.title_zh, &q)
                || entry.aliases.iter().any(|a| contains_query_ci(a, &q));
            if hit {
                candidates.insert(idx);
            }
        }
        if candidates.is_empty() {
            candidates.extend(0..self.entries.len());
        }

        let mut hits: Vec<(usize, i32)> = candidates
            .into_iter()
            .filter_map(|idx| {
                let score = self.score_entry(idx, &q, &q_tokens, lang);
                (score > 0).then_some((idx, score))
            })
            .collect();
        hits.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| self.entries[a.0].id.cmp(&self.entries[b.0].id))
        });
        hits.into_iter()
            .map(|(idx, score)| (&self.entries[idx], score))
            .collect()
    }

    fn score_entry(&self, idx: usize, q: &str, q_tokens: &[String], lang: LangCode) -> i32 {
        let entry = &self.entries[idx];
        let kind_bonus = match entry.kind {
            HelpKind::Component => 30,
            HelpKind::Shortcut => 20,
            HelpKind::Cli => 20,
            HelpKind::TestVector => 15,
            HelpKind::Topic => 10,
            HelpKind::Error => 5,
        };

        let mut best = field_score_ci(&entry.name, q, 1000, 700, 500);
        for alias in &entry.aliases {
            best = best.max(field_score_ci(alias, q, 950, 650, 450));
        }
        best = best.max(field_score_ci(&entry.title_en, q, 900, 620, 420));
        best = best.max(field_score_ci(&entry.title_zh, q, 900, 620, 420));
        for key in &entry.keys {
            best = best.max(field_score_ci(key, q, 880, 600, 400));
        }
        for pin in &entry.pins {
            best = best.max(field_score_ci(&pin.name, q, 800, 550, 380));
        }
        best = best.max(field_score_ci(&entry.category_en, q, 500, 350, 250));
        best = best.max(field_score_ci(&entry.category_zh, q, 500, 350, 250));

        let body_sub = if q.chars().count() >= 2 { 180 } else { 80 };
        if contains_query_ci(&entry.body_en, q) || contains_query_ci(&entry.body_zh, q) {
            best = best.max(body_sub);
        }
        for pin in &entry.pins {
            if contains_query_ci(&pin.desc_en, q) || contains_query_ci(&pin.desc_zh, q) {
                best = best.max(body_sub - 20);
            }
        }

        let mut coverage = 0i32;
        if !q_tokens.is_empty() {
            let matched = q_tokens
                .iter()
                .filter(|t| self.index.contains(t, idx))
                .count();
            coverage = (matched as i32 * 200) / q_tokens.len() as i32;
            if matched == q_tokens.len() {
                coverage += 100;
            }
            let title_matched = q_tokens
                .iter()
                .filter(|t| {
                    contains_plain_ci(&entry.name, t)
                        || contains_plain_ci(&entry.title_en, t)
                        || contains_plain_ci(&entry.title_zh, t)
                        || entry.aliases.iter().any(|a| contains_plain_ci(a, t))
                })
                .count();
            coverage += (title_matched as i32 * 120) / q_tokens.len() as i32;
        }

        let mut fuzzy = 0i32;
        if q.is_ascii() && q.len() >= 2 && best < 900 {
            let targets = std::iter::once(&entry.name)
                .chain(entry.aliases.iter())
                .chain(std::iter::once(&entry.title_en))
                .chain(std::iter::once(&entry.title_zh));
            for target in targets {
                if target.len() > 64 || target.is_empty() {
                    continue;
                }
                if is_subsequence_ci(q, target) {
                    let ratio = (q.len() * 80 / target.len()).min(80) as i32;
                    fuzzy = fuzzy.max(120 + ratio);
                }
            }
            if best + coverage + fuzzy < 400 {
                for target in std::iter::once(&entry.name)
                    .chain(entry.aliases.iter())
                    .chain(std::iter::once(&entry.title_en))
                {
                    if target.len() > 32 || target.is_empty() {
                        continue;
                    }
                    if let Some(dist) = bounded_edit_distance_ci(q, target, 2) {
                        fuzzy = fuzzy.max(220 - 40 * dist as i32);
                    }
                }
            }
        }

        let lang_boost = match lang {
            LangCode::Zh => {
                if contains_query_ci(&entry.title_zh, q) || contains_query_ci(&entry.body_zh, q) {
                    15
                } else {
                    0
                }
            }
            _ => {
                if contains_query_ci(&entry.title_en, q) || contains_query_ci(&entry.body_en, q) {
                    15
                } else {
                    0
                }
            }
        };

        if best == 0 && coverage == 0 && fuzzy == 0 {
            return 0;
        }
        best + coverage + fuzzy + lang_boost + kind_bonus
    }

    fn lookup_by_key(&self, key: &str) -> Option<&HelpEntry> {
        self.by_key.get(key).map(|&i| &self.entries[i])
    }
}

// ---------------------------------------------------------------------------
// Tokenisation and matching helpers
// ---------------------------------------------------------------------------
fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

fn normalize(text: &str) -> String {
    text.trim().to_lowercase()
}

fn split_camel(token: &str) -> Vec<String> {
    let chars: Vec<char> = token.chars().collect();
    let mut parts = Vec::new();
    let mut start = 0;
    for i in 1..chars.len() {
        if chars[i].is_uppercase() && chars[i - 1].is_lowercase() {
            if i > start {
                parts.push(chars[start..i].iter().collect::<String>().to_lowercase());
            }
            start = i;
        }
    }
    if start < chars.len() {
        parts.push(chars[start..].iter().collect::<String>().to_lowercase());
    }
    parts
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut ascii = String::new();
    let mut cjk: Vec<char> = Vec::new();
    let flush_ascii = |ascii: &mut String, tokens: &mut Vec<String>| {
        if ascii.is_empty() {
            return;
        }
        let raw = std::mem::take(ascii);
        let lower = raw.to_lowercase();
        tokens.push(lower.clone());
        if raw.chars().any(|c| c.is_uppercase()) && raw.chars().count() > 2 {
            let parts = split_camel(&raw);
            if parts.len() > 1 {
                tokens.extend(parts);
            }
        }
    };
    let flush_cjk = |cjk: &mut Vec<char>, tokens: &mut Vec<String>| {
        if cjk.is_empty() {
            return;
        }
        for &c in cjk.iter() {
            tokens.push(c.to_string());
        }
        for pair in cjk.windows(2) {
            let mut s = String::new();
            s.push(pair[0]);
            s.push(pair[1]);
            tokens.push(s);
        }
        cjk.clear();
    };
    for c in text.chars() {
        if is_cjk(c) {
            flush_ascii(&mut ascii, &mut tokens);
            cjk.push(c);
        } else if c.is_alphanumeric() {
            flush_cjk(&mut cjk, &mut tokens);
            ascii.push(c);
        } else {
            flush_ascii(&mut ascii, &mut tokens);
            flush_cjk(&mut cjk, &mut tokens);
        }
    }
    flush_ascii(&mut ascii, &mut tokens);
    flush_cjk(&mut cjk, &mut tokens);
    tokens
}

fn find_ci(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if haystack.len() < needle.len() {
        return None;
    }
    let first = needle[0];
    let mut i = 0usize;
    while i + needle.len() <= haystack.len() {
        if haystack[i].to_ascii_lowercase() == first
            && haystack[i..i + needle.len()]
                .iter()
                .zip(needle)
                .all(|(h, n)| h.to_ascii_lowercase() == *n)
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn contains_plain_ci(haystack: &str, q: &str) -> bool {
    if q.is_empty() || haystack.len() < q.len() {
        return false;
    }
    if q.is_ascii() {
        find_ci(haystack.as_bytes(), q.as_bytes()).is_some()
    } else if q.chars().any(|c| c.is_uppercase() || c.is_lowercase()) {
        haystack.to_lowercase().contains(q)
    } else {
        haystack.contains(q)
    }
}

/// Substring match; ASCII queries require word boundaries so "and" does not
/// match inside "nand".  `q` is expected to be lowercase; the haystack is
/// compared case-insensitively without allocating.
fn contains_query_ci(haystack: &str, q: &str) -> bool {
    if q.is_empty() || haystack.len() < q.len() {
        return false;
    }
    let ascii_word = q
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '+' | ',' | '.'));
    if !ascii_word {
        if q.chars().any(|c| c.is_uppercase() || c.is_lowercase()) {
            return haystack.to_lowercase().contains(q);
        }
        return haystack.contains(q);
    }
    let bytes = haystack.as_bytes();
    let qb = q.as_bytes();
    let mut start = 0usize;
    while start < bytes.len() {
        let Some(rel) = find_ci(&bytes[start..], qb) else {
            return false;
        };
        let abs = start + rel;
        let before_ok = abs == 0 || !bytes[abs - 1].is_ascii_alphanumeric();
        let after = abs + qb.len();
        let after_ok = after >= bytes.len() || !bytes[after].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn field_score_ci(text: &str, q: &str, exact: i32, prefix: i32, substr: i32) -> i32 {
    if text.is_empty() {
        return 0;
    }
    if text.eq_ignore_ascii_case(q) {
        return exact;
    }
    let tb = text.as_bytes();
    let qb = q.as_bytes();
    if tb.len() >= qb.len() && tb[..qb.len()].eq_ignore_ascii_case(qb) {
        let extra = (text.chars().count().saturating_sub(q.chars().count())) as i32;
        return prefix - extra.min(60);
    }
    if contains_query_ci(text, q) {
        let extra = (text.chars().count().saturating_sub(q.chars().count())) as i32;
        return substr - (extra / 2).min(60);
    }
    0
}

fn is_subsequence_ci(needle: &str, haystack: &str) -> bool {
    let mut chars = haystack.chars();
    for n in needle.chars() {
        let mut found = false;
        for h in chars.by_ref() {
            if h == n || h.to_ascii_lowercase() == n {
                found = true;
                break;
            }
        }
        if !found {
            return false;
        }
    }
    true
}

fn bounded_edit_distance_ci(a: &str, b: &str, max: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        let mut row_min = cur[0];
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(!ca.eq_ignore_ascii_case(&cb));
            cur[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
            row_min = row_min.min(cur[j + 1]);
        }
        if row_min > max {
            return None;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    let dist = prev[b.len()];
    (dist <= max).then_some(dist)
}

// ---------------------------------------------------------------------------
// Context help and public API
// ---------------------------------------------------------------------------

/// Context used by `F1` to pick the most relevant help entry.
/// Priority: focused element > dialog > error > current view.
#[derive(Clone, Debug, Default)]
pub struct HelpContext<'a> {
    pub element: Option<&'a str>,
    pub dialog: Option<&'a str>,
    pub error: Option<&'a str>,
    pub view: Option<&'a str>,
}

/// Full-text search over all help entries (components, shortcuts, CLI, test
/// vectors, errors, topics). Results are sorted by descending relevance.
pub fn search(query: &str, lang: LangCode) -> Vec<SearchHit> {
    search_limit(query, lang, usize::MAX)
}

pub fn search_limit(query: &str, lang: LangCode, limit: usize) -> Vec<SearchHit> {
    let data = help_data();
    data.search(query, lang)
        .into_iter()
        .take(limit)
        .map(|(entry, score)| SearchHit { entry, score })
        .collect()
}

/// First (best) search result, if any.
pub fn search_first(query: &str, lang: LangCode) -> Option<&'static HelpEntry> {
    let data = help_data();
    data.search(query, lang)
        .into_iter()
        .next()
        .map(|(entry, _)| entry)
}

/// Looks up a component help entry by element name or alias.
pub fn component(name: &str) -> Option<&'static HelpEntry> {
    help_data().component(name)
}

/// Resolves `F1` context help: focused element > dialog > error > view.
pub fn context_help(ctx: &HelpContext<'_>) -> Option<&'static HelpEntry> {
    if let Some(element) = ctx.element
        && let Some(entry) = component(element)
    {
        return Some(entry);
    }
    if let Some(dialog) = ctx.dialog
        && let Some(entry) = help_for_dialog(dialog)
    {
        return Some(entry);
    }
    if let Some(error) = ctx.error
        && let Some(entry) = help_for_error(error)
    {
        return Some(entry);
    }
    if let Some(view) = ctx.view
        && let Some(entry) = help_for_view(view)
    {
        return Some(entry);
    }
    None
}

fn entry_by_id(id: &str) -> Option<&'static HelpEntry> {
    help_data().entry(id)
}

/// Maps a dialog id / i18n key / title to a help entry.
pub fn help_for_dialog(dialog: &str) -> Option<&'static HelpEntry> {
    let d = dialog.trim().to_lowercase();
    if d.is_empty() {
        return None;
    }
    let id = if d.contains("setting") || d.contains("preference") || d.contains("设置") {
        "topic:settings"
    } else if d.contains("shortcut") || d.contains("快捷键") {
        "topic:shortcuts"
    } else if d.contains("about") || d.contains("关于") {
        "topic:about"
    } else if d.contains("attribute") || d.contains("attr_dialog") || d.contains("属性") {
        "topic:attributes"
    } else if d.contains("testvector")
        || d.contains("test-vector")
        || d.contains("test_vector")
        || d.contains("testdata")
        || d.contains("测试向量")
    {
        "test-vector:language"
    } else if d.contains("fsm") || d.contains("状态机") {
        "topic:fsm"
    } else if d.contains("expression") || d.contains("表达式") {
        "topic:expressions"
    } else if d.contains("dataeditor")
        || d.contains("data-editor")
        || d.contains("data_editor")
        || d.contains("rom")
        || d.contains("数据编辑")
    {
        "topic:data-editor"
    } else if d.contains("truthtable")
        || d.contains("truth-table")
        || d.contains("truth_table")
        || d.contains("tabledialog")
        || d.contains("karnaugh")
        || d.contains("真值表")
        || d.contains("卡诺图")
    {
        "topic:truth-table"
    } else if d.contains("graph") || d.contains("oscillo") || d.contains("数据图") {
        "topic:graph"
    } else if d.contains("terminal") || d.contains("终端") {
        "topic:terminal"
    } else if d.contains("error") || d.contains("错误") {
        "topic:errors"
    } else if d.contains("palette") || d.contains("命令面板") {
        "topic:command-palette"
    } else if d.contains("numbering") || d.contains("itempicker") {
        "topic:attributes"
    } else {
        return None;
    };
    entry_by_id(id)
}

/// Maps a view / panel id to a help entry.
pub fn help_for_view(view: &str) -> Option<&'static HelpEntry> {
    let v = view.trim().to_lowercase();
    if v.is_empty() {
        return None;
    }
    let id = if v.contains("schematic")
        || v.contains("canvas")
        || v.contains("editor")
        || v.contains("circuit")
        || v.contains("原理图")
        || v.contains("画布")
    {
        "topic:canvas"
    } else if v.contains("waveform")
        || v.contains("graph")
        || v.contains("scope")
        || v.contains("波形")
        || v.contains("数据图")
    {
        "topic:graph"
    } else if v.contains("test") || v.contains("测试") {
        "test-vector:language"
    } else if v.contains("fsm") || v.contains("状态机") {
        "topic:fsm"
    } else if v.contains("library") || v.contains("component") || v.contains("元件库") {
        "topic:library"
    } else if v.contains("inspector") || v.contains("检查器") {
        "topic:inspector"
    } else if v.contains("cli") || v.contains("console") || v.contains("命令行") {
        "cli:overview"
    } else if v.contains("setting") || v.contains("设置") {
        "topic:settings"
    } else if v.contains("help") || v.contains("帮助") {
        "topic:shortcuts"
    } else {
        return None;
    };
    entry_by_id(id)
}

/// Maps a new-UI i18n key (menu/command/dialog) to a help entry.
pub fn help_for_key(key: &str) -> Option<&'static HelpEntry> {
    let k = key.trim();
    if k.is_empty() {
        return None;
    }
    let id = match k {
        "menu.shortcuts" | "cmd.shortcuts" | "shortcuts.title" | "shortcuts.close" => {
            Some("topic:shortcuts")
        }
        "cmd.settings"
        | "menu.settings"
        | "dialog.settings_title"
        | "settings.appearance"
        | "settings.simulation"
        | "settings.editor"
        | "settings.language"
        | "settings.plugins"
        | "settings.about"
        | "settings.theme"
        | "menu.theme"
        | "cmd.theme"
        | "toast.theme"
        | "status.theme" => Some("topic:settings"),
        "cmd.palette"
        | "menu.command_palette"
        | "palette.placeholder"
        | "palette.commands"
        | "palette.elements"
        | "palette.recent"
        | "palette.empty"
        | "palette.hint" => Some("topic:command-palette"),
        "cmd.about" | "menu.about" | "settings.about_body" | "settings.about_version" => {
            Some("topic:about")
        }
        "error.open_failed" | "error.save_failed" | "error.sim_failed" | "error.parse_failed"
        | "status.error" | "panel.sim_error" => Some("topic:errors"),
        "menu.find"
        | "menu.toggle_left"
        | "panel.library"
        | "panel.search_placeholder"
        | "panel.library_empty"
        | "panel.library_builtin"
        | "panel.library_circuits" => Some("topic:library"),
        "menu.toggle_right"
        | "panel.inspector"
        | "panel.inspector_empty"
        | "panel.inspector_element"
        | "panel.inspector_wire"
        | "panel.inspector_simulation" => Some("topic:inspector"),
        "toolbar.schematic"
        | "canvas.sheet_label"
        | "canvas.hint_select"
        | "canvas.hint_wire"
        | "canvas.hint_place"
        | "canvas.rotate"
        | "canvas.flip_wire"
        | "canvas.split_wire"
        | "canvas.place_tunnel"
        | "canvas.pipette_copy"
        | "canvas.pipette_replace"
        | "canvas.program"
        | "canvas.wire_mode_rect"
        | "canvas.wire_mode_diag"
        | "menu.zoom_in"
        | "menu.zoom_out"
        | "menu.fit"
        | "menu.reset_zoom"
        | "menu.show_grid"
        | "cmd.fit" => Some("topic:canvas"),
        "toolbar.waveform" => Some("topic:graph"),
        "toolbar.tests" => Some("test-vector:language"),
        "menu.run" | "menu.stop" | "menu.step" | "menu.reset_sim" | "menu.clock_step"
        | "cmd.run" | "cmd.stop" | "cmd.step" | "cmd.reset" | "cmd.clock" | "toolbar.run"
        | "toolbar.stop" | "toolbar.step" | "toolbar.reset" | "menu.new" | "menu.open"
        | "menu.save" | "menu.save_as" | "menu.close" | "menu.exit" | "cmd.new" | "cmd.open"
        | "cmd.save" | "cmd.save_as" | "cmd.close" | "menu.undo" | "menu.redo" | "menu.cut"
        | "menu.copy" | "menu.paste" | "menu.duplicate" | "menu.delete" | "menu.select_all"
        | "cmd.undo" | "cmd.redo" | "cmd.delete" | "cmd.select_all" | "menu.help" => {
            Some("topic:shortcuts")
        }
        _ => None,
    };
    if let Some(id) = id {
        return entry_by_id(id);
    }
    if k.starts_with("err_") || k.starts_with("cli_") || k.starts_with("msg_") {
        return help_data().lookup_by_key(k);
    }
    None
}

/// Jumps to an error entry by message key (`err_*`, `cli_*`, `msg_*`) or by
/// message text (English or Chinese).
pub fn help_for_error(text: &str) -> Option<&'static HelpEntry> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let data = help_data();
    if let Some(entry) = data.lookup_by_key(trimmed) {
        return Some(entry);
    }
    data.search(trimmed, LangCode::En)
        .into_iter()
        .map(|(entry, _)| entry)
        .find(|entry| entry.kind == HelpKind::Error)
}

/// Maps a CLI exit code to its help entry.
pub fn help_for_cli_exit(code: i32) -> Option<&'static HelpEntry> {
    let id = match code {
        0 => "cli:overview",
        1..=99 => "error:cli_thereAreTestFailures",
        100 => "error:cli_notEnoughArgumentsGiven",
        101 => "error:cli_command_N_hasNoSubCommand_N",
        104 => "error:cli_noArgument_N_available",
        105 => "error:cli_nonOptionalArgumentMissing_N",
        106 => "error:cli_notABool_N",
        203 => "error:cli_invalidType_N",
        _ => "cli:exit-codes",
    };
    entry_by_id(id).or_else(|| entry_by_id("cli:exit-codes"))
}

/// Looks up a shortcut entry by its key caps (e.g. `Ctrl+K`, `F1`, `Space`).
pub fn help_for_shortcut(keys: &str) -> Option<&'static HelpEntry> {
    let k = keys.trim().to_lowercase();
    if k.is_empty() {
        return None;
    }
    let data = help_data();
    if let Some(&idx) = data.by_name.get(&k)
        && data.entries[idx].kind == HelpKind::Shortcut
    {
        return Some(&data.entries[idx]);
    }
    data.search(&k, LangCode::En)
        .into_iter()
        .find(|(entry, _)| entry.kind == HelpKind::Shortcut)
        .map(|(entry, _)| entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn component_entries_are_complete() {
        let data = help_data();
        let components: Vec<&HelpEntry> = data
            .entries()
            .iter()
            .filter(|e| e.kind == HelpKind::Component)
            .collect();
        assert_eq!(components.len(), 241);
        assert_eq!(data.component_count(), 241);
        let pins: usize = components.iter().map(|e| e.pins.len()).sum();
        assert_eq!(pins, 302);
        for entry in &components {
            assert!(!entry.title_en.trim().is_empty(), "{}", entry.id);
            assert!(!entry.title_zh.trim().is_empty(), "{}", entry.id);
            assert!(!entry.body_en.trim().is_empty(), "{}", entry.id);
            assert!(!entry.body_zh.trim().is_empty(), "{}", entry.id);
            assert!(
                component(&entry.name).is_some(),
                "component {} not resolvable",
                entry.name
            );
        }
        let and = component("And").expect("And");
        assert_eq!(and.title_zh, "与门");
        assert!(and.body_en.contains("AND gate"));
        assert!(and.body_zh.contains("与门"));
        let rf = component("RegisterFile").expect("RegisterFile");
        assert_eq!(rf.title_zh, "寄存器堆");
        assert_eq!(rf.pins.len(), 8);
        assert!(
            rf.pins
                .iter()
                .any(|p| p.name == "Din" && !p.desc_zh.is_empty())
        );
        let dff = component("D_FF").expect("D_FF");
        assert!(!dff.pins.is_empty());
        let lib = component("7400").expect("7400");
        assert_eq!(lib.title_zh, "四路2输入与非门");
        assert!(lib.body_en.contains("Library circuit"));
        assert!(lib.body_zh.contains("库电路"));
        let eprom = component("28c256").expect("28c256");
        assert!(eprom.body_zh.contains("EEPROM"));
        let legacy = component("Diode").expect("Diode");
        assert!(legacy.is_component());
        // Case-insensitive lookup and alias lookup.
        assert_eq!(component("and").unwrap().id, "component:And");
        assert_eq!(component("寄存器堆").unwrap().id, "component:RegisterFile");
        assert!(component("no-such-component").is_none());
    }

    #[test]
    fn all_entries_are_bilingual_and_unique() {
        let data = help_data();
        let mut ids = HashSet::new();
        let mut counts: HashMap<&'static str, usize> = HashMap::new();
        for entry in data.entries() {
            assert!(ids.insert(entry.id.as_str()), "duplicate id {}", entry.id);
            for (name, text) in [
                ("title_en", &entry.title_en),
                ("title_zh", &entry.title_zh),
                ("body_en", &entry.body_en),
                ("body_zh", &entry.body_zh),
            ] {
                assert!(!text.trim().is_empty(), "empty {name} in {}", entry.id);
            }
            let key = match entry.kind {
                HelpKind::Component => "component",
                HelpKind::Shortcut => "shortcut",
                HelpKind::Cli => "cli",
                HelpKind::TestVector => "test_vector",
                HelpKind::Error => "error",
                HelpKind::Topic => "topic",
            };
            *counts.entry(key).or_default() += 1;
        }
        assert_eq!(counts.get("component"), Some(&241));
        assert_eq!(counts.get("shortcut"), Some(&109));
        assert_eq!(counts.get("cli"), Some(&7));
        assert_eq!(counts.get("test_vector"), Some(&7));
        assert_eq!(counts.get("topic"), Some(&19));
        assert_eq!(counts.get("error"), Some(&223));
        // Every component has its i18n keys wired for error/help lookup.
        let and = data.entry("component:And").unwrap();
        assert!(and.keys.contains(&"elem_And".to_string()));
        assert!(and.keys.contains(&"elem_And_tt".to_string()));
        // Example links are exposed as digital-rs:// URLs.
        let rf = data.entry("component:RegisterFile").unwrap();
        assert!(!rf.examples.is_empty());
        assert!(rf.example_links()[0].starts_with("digital-rs://example/"));
    }

    #[test]
    fn search_first_results() {
        let cases: &[(&str, &str)] = &[
            ("And", "component:And"),
            ("and", "component:And"),
            ("与门", "component:And"),
            ("或门", "component:Or"),
            ("加法器", "component:Add"),
            ("7400", "component:7400"),
            ("74194", "component:74194"),
            ("RegisterFile", "component:RegisterFile"),
            ("寄存器堆", "component:RegisterFile"),
            ("D_FF", "component:D_FF"),
            ("Seven-Seg", "component:Seven-Seg"),
            ("xor", "component:XOr"),
            ("flip flop", "component:D_FF"),
            ("shift register", "component:74198"),
            ("repeat", "test-vector:language"),
            ("test vector", "test-vector:language"),
            ("Ctrl+K", "shortcut:s8:0"),
            ("Ctrl+N", "shortcut:s1:0"),
            ("F1", "shortcut:s1:12"),
            ("Space", "shortcut:s1:17"),
            ("test -circ", "cli:test"),
            ("cli run", "cli:run"),
            ("CLI", "cli:overview"),
            ("settings", "topic:settings"),
            ("shortcut", "topic:shortcuts"),
            ("err_duplicatePinLabel", "error:err_duplicatePinLabel"),
            ("no = found", "error:err_pinMap_noEqualsfound"),
        ];
        for (query, expected) in cases {
            let first = search_first(query, LangCode::En)
                .unwrap_or_else(|| panic!("no result for {query:?}"));
            assert_eq!(first.id, *expected, "query {query:?} -> {}", first.id);
        }
        // Chinese queries work regardless of the UI language.
        assert_eq!(
            search_first("寄存器堆", LangCode::En).unwrap().id,
            "component:RegisterFile"
        );
        assert_eq!(
            search_first("与门", LangCode::Zh).unwrap().id,
            "component:And"
        );
        // Fuzzy matching: typo / subsequence.
        assert_eq!(
            search_first("adr", LangCode::En).unwrap().id,
            "component:Add"
        );
        assert_eq!(
            search_first("adr", LangCode::En).unwrap().id,
            "component:Add"
        );
        assert_eq!(
            search_first("regfile", LangCode::En).unwrap().id,
            "component:RegisterFile"
        );
        assert_eq!(
            search_first("shorcut", LangCode::En).unwrap().id,
            "topic:shortcuts"
        );
        let osc = search_first("oscillate", LangCode::En).unwrap();
        assert_eq!(osc.kind, HelpKind::Error);
    }

    #[test]
    fn search_limits_and_empty_queries() {
        assert!(search("", LangCode::En).is_empty());
        assert!(search("   ", LangCode::Zh).is_empty());
        let all = search("register", LangCode::En);
        assert!(all.len() > 1);
        assert!(all.windows(2).all(|w| w[0].score >= w[1].score));
        let limited = search_limit("register", LangCode::En, 3);
        assert_eq!(limited.len(), 3);
        assert_eq!(limited[0].entry.id, all[0].entry.id);
        assert!(search("qqqqzzzzxxxx", LangCode::En).is_empty());
    }

    #[test]
    fn context_help_priority_and_lookups() {
        let ctx = HelpContext {
            element: Some("And"),
            dialog: Some("settings"),
            error: Some("err_duplicatePinLabel"),
            view: Some("tests"),
        };
        assert_eq!(context_help(&ctx).unwrap().id, "component:And");
        let ctx = HelpContext {
            element: None,
            dialog: Some("settings"),
            error: Some("err_duplicatePinLabel"),
            view: Some("tests"),
        };
        assert_eq!(context_help(&ctx).unwrap().id, "topic:settings");
        let ctx = HelpContext {
            element: None,
            dialog: None,
            error: Some("err_duplicatePinLabel"),
            view: Some("tests"),
        };
        assert_eq!(
            context_help(&ctx).unwrap().id,
            "error:err_duplicatePinLabel"
        );
        let ctx = HelpContext {
            element: None,
            dialog: None,
            error: None,
            view: Some("tests"),
        };
        assert_eq!(context_help(&ctx).unwrap().id, "test-vector:language");
        assert!(context_help(&HelpContext::default()).is_none());
        assert!(
            context_help(&HelpContext {
                element: Some("no-such"),
                ..Default::default()
            })
            .is_none()
        );

        assert_eq!(
            help_for_dialog("dialog.settings_title").unwrap().id,
            "topic:settings"
        );
        assert_eq!(
            help_for_dialog("AttributeDialog").unwrap().id,
            "topic:attributes"
        );
        assert_eq!(
            help_for_dialog("msg_testVectorHelp").unwrap().id,
            "test-vector:language"
        );
        assert_eq!(help_for_dialog("msg_fsmHelp").unwrap().id, "topic:fsm");
        assert_eq!(help_for_view("schematic").unwrap().id, "topic:canvas");
        assert_eq!(help_for_view("waveform").unwrap().id, "topic:graph");
        assert_eq!(help_for_view("library").unwrap().id, "topic:library");
        assert_eq!(
            help_for_key("menu.shortcuts").unwrap().id,
            "topic:shortcuts"
        );
        assert_eq!(help_for_key("cmd.settings").unwrap().id, "topic:settings");
        assert_eq!(
            help_for_key("error.parse_failed").unwrap().id,
            "topic:errors"
        );
        assert_eq!(
            help_for_key("toolbar.tests").unwrap().id,
            "test-vector:language"
        );
        assert!(help_for_key("no.such.key").is_none());
        assert_eq!(help_for_shortcut("Ctrl+K").unwrap().id, "shortcut:s8:0");
        assert_eq!(help_for_shortcut("F1").unwrap().id, "shortcut:s1:12");
        assert_eq!(help_for_shortcut("Space").unwrap().id, "shortcut:s1:17");
    }
    #[test]
    fn error_and_cli_exit_lookup() {
        let e = help_for_error("err_duplicatePinLabel").unwrap();
        assert_eq!(e.id, "error:err_duplicatePinLabel");
        assert!(e.body_en.contains("exists twice"));
        assert!(e.body_zh.contains("重复"));
        let e = help_for_error("No = found!").unwrap();
        assert_eq!(e.id, "error:err_pinMap_noEqualsfound");
        let e = help_for_error("管脚 ''{0}'' 在组件 ''{1}'' 中重复").unwrap();
        assert_eq!(e.id, "error:err_duplicatePinLabel");
        assert!(help_for_error("").is_none());
        assert_eq!(
            help_for_cli_exit(100).unwrap().id,
            "error:cli_notEnoughArgumentsGiven"
        );
        assert_eq!(
            help_for_cli_exit(1).unwrap().id,
            "error:cli_thereAreTestFailures"
        );
        assert_eq!(help_for_cli_exit(200).unwrap().id, "cli:exit-codes");
        assert_eq!(help_for_cli_exit(0).unwrap().id, "cli:overview");
    }

    #[test]
    fn open_and_search_performance_sanity() {
        let t0 = Instant::now();
        let raw: RawHelp = serde_json::from_str(HELP_JSON).expect("valid help json");
        let data = HelpData::from_entries(raw.entries);
        let open = t0.elapsed();
        assert!(
            open < Duration::from_millis(50),
            "help open took {open:?} (budget 50 ms)"
        );
        assert_eq!(data.component_count(), 241);

        let _ = help_data();
        let queries = [
            "And",
            "与门",
            "register",
            "shift register",
            "Ctrl+K",
            "test -circ",
            "repeat",
            "settings",
            "err_duplicatePinLabel",
            "adr",
        ];
        let mut worst = Duration::ZERO;
        for q in queries {
            let t = Instant::now();
            let hits = search(q, LangCode::Zh);
            let elapsed = t.elapsed();
            worst = worst.max(elapsed);
            assert!(!hits.is_empty(), "no hits for {q}");
            assert!(
                elapsed < Duration::from_millis(20),
                "search {q:?} took {elapsed:?} (budget 20 ms)"
            );
        }
        let t = Instant::now();
        assert!(help_data().entry("component:And").is_some());
        assert!(t.elapsed() < Duration::from_millis(50));
        eprintln!("help open {open:?}, worst search {worst:?}");
    }
}
