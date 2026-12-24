//! HDL code view: line numbers, monospace typography and token colouring for
//! Verilog / VHDL / generic HDL text.

use std::ops::Range;

use gpui::{
    Div, ElementId, Font, FontWeight, Hsla, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledText, TextRun, div, font, prelude::*, px, relative,
};

use super::Handler;
use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::widgets::{self, Tone, space, transparent, with_alpha};

/// Monospace glyph advance as a fraction of the font size (used for gutter
/// sizing only).
const MONO_ADVANCE_RATIO: f32 = 0.62;
/// Body line height multiplier (design brief §5: comfortable body = 1.5).
const LINE_HEIGHT_BODY: f32 = 1.5;
/// Error line background alpha.
const ERROR_LINE_ALPHA: f32 = 0.10;

/// HDL dialect used for keyword highlighting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HdlLanguage {
    #[default]
    Generic,
    Verilog,
    Vhdl,
}

impl HdlLanguage {
    pub fn label(self) -> &'static str {
        match self {
            HdlLanguage::Generic => "HDL",
            HdlLanguage::Verilog => "Verilog",
            HdlLanguage::Vhdl => "VHDL",
        }
    }
}

/// Lexical class of a code token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    Type,
    Number,
    String,
    Comment,
    Operator,
    Punctuation,
    Identifier,
    Whitespace,
    Other,
}

/// Byte range of one token inside a single source line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

const VERILOG_KEYWORDS: &[&str] = &[
    "module",
    "endmodule",
    "input",
    "output",
    "inout",
    "assign",
    "always",
    "always_ff",
    "always_comb",
    "always_latch",
    "begin",
    "end",
    "if",
    "else",
    "case",
    "casez",
    "casex",
    "endcase",
    "default",
    "for",
    "while",
    "repeat",
    "forever",
    "parameter",
    "localparam",
    "function",
    "endfunction",
    "task",
    "endtask",
    "posedge",
    "negedge",
    "initial",
    "generate",
    "endgenerate",
    "return",
    "typedef",
    "enum",
    "struct",
    "packed",
    "interface",
    "endinterface",
    "modport",
    "package",
    "endpackage",
    "import",
    "export",
];

const VERILOG_TYPES: &[&str] = &[
    "wire", "reg", "logic", "integer", "signed", "unsigned", "bit", "byte", "int", "real", "time",
    "genvar", "tri", "wand", "wor",
];

const VHDL_KEYWORDS: &[&str] = &[
    "library",
    "use",
    "entity",
    "architecture",
    "is",
    "begin",
    "end",
    "signal",
    "variable",
    "constant",
    "process",
    "if",
    "then",
    "else",
    "elsif",
    "case",
    "when",
    "others",
    "for",
    "loop",
    "generate",
    "port",
    "map",
    "in",
    "out",
    "inout",
    "downto",
    "to",
    "and",
    "or",
    "not",
    "xor",
    "nand",
    "nor",
    "xnor",
    "rising_edge",
    "falling_edge",
    "component",
    "package",
    "body",
    "type",
    "subtype",
    "range",
    "wait",
    "until",
    "after",
    "with",
    "select",
    "all",
    "open",
    "buffer",
    "generic",
    "attribute",
    "function",
    "procedure",
    "return",
    "of",
    "on",
    "severity",
    "report",
    "assert",
    "null",
];

const VHDL_TYPES: &[&str] = &[
    "std_logic",
    "std_logic_vector",
    "std_ulogic",
    "std_ulogic_vector",
    "unsigned",
    "signed",
    "integer",
    "natural",
    "positive",
    "boolean",
    "bit",
    "bit_vector",
    "real",
    "time",
    "string",
    "character",
];

fn is_verilog(language: HdlLanguage) -> bool {
    matches!(language, HdlLanguage::Verilog | HdlLanguage::Generic)
}

fn is_vhdl(language: HdlLanguage) -> bool {
    matches!(language, HdlLanguage::Vhdl | HdlLanguage::Generic)
}

/// True when `word` is a control/structure keyword in `language`.
pub fn is_keyword(word: &str, language: HdlLanguage) -> bool {
    (is_verilog(language) && VERILOG_KEYWORDS.contains(&word))
        || (is_vhdl(language) && VHDL_KEYWORDS.contains(&word))
}

/// True when `word` is a data type in `language`.
pub fn is_type(word: &str, language: HdlLanguage) -> bool {
    (is_verilog(language) && VERILOG_TYPES.contains(&word))
        || (is_vhdl(language) && VHDL_TYPES.contains(&word))
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_' || byte == b'$'
}

fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$'
}

fn is_operator_char(ch: char) -> bool {
    matches!(
        ch,
        '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '~' | '!' | '<' | '>' | '=' | '?' | '@'
    )
}

fn is_punctuation_char(ch: char) -> bool {
    matches!(
        ch,
        '(' | ')' | '[' | ']' | '{' | '}' | '.' | ',' | ';' | ':'
    )
}

fn push_token(tokens: &mut Vec<Token>, start: usize, end: usize, kind: TokenKind) {
    if end > start {
        tokens.push(Token { start, end, kind });
    }
}

/// Tokenizes one source line. The returned tokens cover the whole line
/// contiguously (including whitespace), so concatenating their slices
/// reproduces the input exactly.
pub fn tokenize_line(line: &str, language: HdlLanguage) -> Vec<Token> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let rest = &line[i..];
        let ch = rest.chars().next().unwrap_or('\0');
        // Comments.
        if (is_vhdl(language) && rest.starts_with("--"))
            || (is_verilog(language) && rest.starts_with("//"))
        {
            push_token(&mut tokens, i, len, TokenKind::Comment);
            break;
        }
        if rest.starts_with("/*") {
            let end = rest.find("*/").map(|offset| i + offset + 2).unwrap_or(len);
            push_token(&mut tokens, i, end, TokenKind::Comment);
            i = end;
            continue;
        }
        // Whitespace.
        if ch.is_whitespace() {
            let mut end = i + ch.len_utf8();
            while end < len {
                let next = line[end..].chars().next().unwrap_or('\0');
                if next.is_whitespace() {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            push_token(&mut tokens, i, end, TokenKind::Whitespace);
            i = end;
            continue;
        }
        // Strings.
        if ch == '"' {
            let mut end = i + 1;
            let mut escaped = false;
            while end < len {
                let next = line[end..].chars().next().unwrap_or('\0');
                end += next.len_utf8();
                if escaped {
                    escaped = false;
                } else if next == '\\' {
                    escaped = true;
                } else if next == '"' {
                    break;
                }
            }
            push_token(&mut tokens, i, end, TokenKind::String);
            i = end;
            continue;
        }
        // Numbers (including Verilog sized literals and VHDL based literals).
        let sized_literal = ch == '\''
            && rest
                .chars()
                .nth(1)
                .is_some_and(|next| matches!(next, 'b' | 'B' | 'h' | 'H' | 'd' | 'D' | 'o' | 'O'));
        if ch.is_ascii_digit() || sized_literal {
            let mut end = i + ch.len_utf8();
            while end < len {
                let next = line[end..].chars().next().unwrap_or('\0');
                if next.is_ascii_alphanumeric() || matches!(next, '_' | '\'' | '#' | '.') {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            push_token(&mut tokens, i, end, TokenKind::Number);
            i = end;
            continue;
        }
        // Identifiers / keywords / types.
        if is_ident_start(bytes[i]) {
            let mut end = i + 1;
            while end < len && is_ident_continue(bytes[end]) {
                end += 1;
            }
            let word = &line[i..end];
            let kind = if is_type(word, language) {
                TokenKind::Type
            } else if is_keyword(word, language) {
                TokenKind::Keyword
            } else {
                TokenKind::Identifier
            };
            push_token(&mut tokens, i, end, kind);
            i = end;
            continue;
        }
        // Multi-character operators.
        let two = rest.get(..2).unwrap_or("");
        let three = rest.get(..3).unwrap_or("");
        let multi = [
            "===", "!==", "<<<", ">>>", "<==", "==>", "<=>", "**", "<=", ">=", "==", "!=", "&&",
            "||", "=>", ":=", "<<", ">>", "~&", "~|", "~^", "^~", "+=", "-=",
        ];
        if let Some(op) = multi
            .iter()
            .find(|op| (op.len() == 3 && three == **op) || (op.len() == 2 && two == **op))
        {
            let end = i + op.len();
            push_token(&mut tokens, i, end, TokenKind::Operator);
            i = end;
            continue;
        }
        if is_operator_char(ch) {
            let end = i + ch.len_utf8();
            push_token(&mut tokens, i, end, TokenKind::Operator);
            i = end;
            continue;
        }
        if is_punctuation_char(ch) {
            let end = i + ch.len_utf8();
            push_token(&mut tokens, i, end, TokenKind::Punctuation);
            i = end;
            continue;
        }
        let end = i + ch.len_utf8();
        push_token(&mut tokens, i, end, TokenKind::Other);
        i = end;
    }
    tokens
}

/// Theme colour for a token kind.
pub fn token_color(theme: &Theme, kind: TokenKind) -> gpui::Rgba {
    let tokens = &theme.tokens;
    match kind {
        TokenKind::Keyword => tokens.accent,
        TokenKind::Type => tokens.info,
        TokenKind::Number => tokens.warn,
        TokenKind::String => tokens.ok,
        TokenKind::Comment => tokens.ink3,
        TokenKind::Operator | TokenKind::Punctuation => tokens.ink2,
        TokenKind::Identifier | TokenKind::Whitespace | TokenKind::Other => tokens.ink,
    }
}

/// Splits source text into lines (`\r\n` and `\n` both supported). Empty
/// source yields one empty line.
pub fn split_lines(source: &str) -> Vec<&str> {
    let lines: Vec<&str> = source.lines().collect();
    if lines.is_empty() { vec![""] } else { lines }
}

/// Number of lines in `source` (at least one).
pub fn line_count(source: &str) -> usize {
    split_lines(source).len()
}

/// Clamped visible line range for virtualized rendering.
pub fn visible_range(scroll_top: usize, viewport_lines: usize, total: usize) -> Range<usize> {
    let start = scroll_top.min(total);
    let end = start.saturating_add(viewport_lines).min(total);
    start..end
}

/// Width of the line-number gutter.
pub fn gutter_width(theme: &Theme, line_count: usize) -> f32 {
    let digits = line_count.max(1).to_string().len() as f32;
    theme.layout.control + digits * theme.sizes.xs * MONO_ADVANCE_RATIO
}

/// Height of one code line.
pub fn line_height(theme: &Theme) -> f32 {
    theme.sizes.sm * LINE_HEIGHT_BODY
}

/// Labels for the code view. `from_lang` fills the shared i18n keys; callers
/// override the remaining strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HdlLabels {
    pub title: String,
    pub empty: String,
    pub lines: String,
    pub language: String,
    pub copy: String,
}

impl HdlLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            empty: t(lang, "palette.empty").to_owned(),
            ..Self::default()
        }
    }
}

/// Props accepted by [`render`] / [`render_with_handlers`].
#[derive(Clone, Debug)]
pub struct HdlProps {
    pub id: String,
    pub source: String,
    pub language: HdlLanguage,
    pub first_line: usize,
    pub highlight_line: Option<usize>,
    pub error_lines: Vec<usize>,
    pub visible_lines: Option<Range<usize>>,
    pub labels: HdlLabels,
    pub show_header: bool,
}

impl Default for HdlProps {
    fn default() -> Self {
        Self {
            id: "hdl".to_owned(),
            source: String::new(),
            language: HdlLanguage::Generic,
            first_line: 1,
            highlight_line: None,
            error_lines: Vec::new(),
            visible_lines: None,
            labels: HdlLabels::default(),
            show_header: true,
        }
    }
}

/// Emitted when a code line is clicked (0-based line index).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineClicked {
    pub index: usize,
}

/// Optional callbacks for the code view.
#[derive(Clone, Default)]
pub struct HdlHandlers {
    pub on_line: Option<Handler<LineClicked>>,
}

/// Renders the code view without callbacks.
pub fn render(theme: &Theme, props: &HdlProps) -> Div {
    render_with_handlers(theme, props, HdlHandlers::default())
}

/// Renders the code view with an optional line-click callback.
pub fn render_with_handlers(theme: &Theme, props: &HdlProps, handlers: HdlHandlers) -> Div {
    let tokens = &theme.tokens;
    let lines = split_lines(&props.source);
    let total = lines.len();
    let mut root = div()
        .flex()
        .flex_col()
        .size_full()
        .bg(tokens.bg)
        .text_color(tokens.ink);
    if props.show_header {
        root = root.child(render_header(theme, props, total));
    }
    if props.source.is_empty() && !props.labels.empty.is_empty() {
        return root.child(div().flex_1().flex().items_center().justify_center().child(
            widgets::empty_state(theme, props.labels.empty.clone(), None),
        ));
    }
    let range = props.visible_lines.clone().unwrap_or(0..total);
    let start = range.start.min(total);
    let end = range.end.min(total).max(start);
    let gutter = gutter_width(theme, total);
    let row_h = line_height(theme);
    let mono = theme.fonts.mono.clone();

    let mut code = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-scroll",
            props.id
        ))))
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.))
        .overflow_y_scroll()
        .bg(tokens.bg);
    for index in start..end {
        let line = lines.get(index).copied().unwrap_or("");
        let line_no = props.first_line + index;
        let is_highlight = props.highlight_line == Some(index);
        let is_error = props.error_lines.contains(&index);
        let clear = transparent(tokens.bg);
        let bg = if is_error {
            with_alpha(tokens.err, ERROR_LINE_ALPHA)
        } else if is_highlight {
            tokens.accent_soft
        } else {
            clear
        };
        let accent = if is_error {
            tokens.err
        } else if is_highlight {
            tokens.accent
        } else {
            clear
        };
        let mut gutter_el = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
            .gap(px(space::S1))
            .w(px(gutter))
            .flex_shrink_0()
            .pr(px(space::S2))
            .border_r_1()
            .border_color(tokens.line)
            .font_family(mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(if is_error {
                tokens.err
            } else if is_highlight {
                tokens.accent
            } else {
                tokens.ink3
            });
        if is_error {
            gutter_el = gutter_el.child(div().font_weight(FontWeight::SEMIBOLD).child("!"));
        }
        gutter_el = gutter_el.child(line_no.to_string());

        let code_el = if line.is_empty() {
            div()
                .flex_1()
                .min_w(px(0.))
                .pl(px(space::S3))
                .font_family(mono.clone())
                .text_size(px(theme.sizes.sm))
                .line_height(relative(LINE_HEIGHT_BODY))
                .whitespace_nowrap()
                .child(" ")
        } else {
            let runs: Vec<TextRun> = tokenize_line(line, props.language)
                .into_iter()
                .map(|token| TextRun {
                    len: token.end - token.start,
                    font: Font {
                        weight: FontWeight::MEDIUM,
                        ..font(mono.clone())
                    },
                    color: Hsla::from(token_color(theme, token.kind)),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                })
                .collect();
            div()
                .flex_1()
                .min_w(px(0.))
                .pl(px(space::S3))
                .font_family(mono.clone())
                .text_size(px(theme.sizes.sm))
                .line_height(relative(LINE_HEIGHT_BODY))
                .whitespace_nowrap()
                .child(StyledText::new(line.to_owned()).with_runs(runs))
        };

        let mut row = div()
            .id(ElementId::named_usize(
                SharedString::from(format!("{}-line", props.id)),
                index,
            ))
            .flex()
            .flex_row()
            .items_start()
            .min_h(px(row_h))
            .bg(bg)
            .border_l_2()
            .border_color(accent)
            .hover(|style| style.bg(tokens.hover))
            .child(gutter_el)
            .child(code_el);
        if let Some(callback) = &handlers.on_line {
            let callback = callback.clone();
            row = row.cursor_pointer().on_click(move |_, window, cx| {
                callback(&LineClicked { index }, window, cx);
            });
        }
        code = code.child(row);
    }
    root.child(code)
}

fn render_header(theme: &Theme, props: &HdlProps, total: usize) -> Div {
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
    left = left.child(
        div()
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink3)
            .whitespace_nowrap()
            .child(format!("{} \u{00b7} {}", props.language.label(), total)),
    );
    let mut right = div().flex().flex_row().items_center().gap(px(space::S2));
    if !props.error_lines.is_empty() {
        right = right.child(widgets::status_badge(
            theme,
            props.error_lines.len().to_string(),
            Tone::Err,
        ));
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
        .child(right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::ThemeId;

    fn theme() -> Theme {
        Theme::from_id(ThemeId::ClearLight)
    }

    fn kinds(line: &str, language: HdlLanguage) -> Vec<(TokenKind, &str)> {
        tokenize_line(line, language)
            .into_iter()
            .map(|token| (token.kind, &line[token.start..token.end]))
            .collect()
    }

    #[test]
    fn tokens_cover_the_whole_line() {
        let lines = [
            "module counter(input clk, output reg [3:0] q);",
            "  always @(posedge clk) q <= q + 4'b0001; // increment",
            "  -- VHDL comment with 中文",
            "  assign y = (a && b) ? 8'hFF : 8'h00;",
            "  /* block comment */ wire x;",
            "",
        ];
        for line in lines {
            for language in [
                HdlLanguage::Generic,
                HdlLanguage::Verilog,
                HdlLanguage::Vhdl,
            ] {
                let tokens = tokenize_line(line, language);
                let mut rebuilt = String::new();
                let mut cursor = 0;
                for token in &tokens {
                    assert_eq!(token.start, cursor, "tokens must be contiguous");
                    assert!(token.end > token.start);
                    rebuilt.push_str(&line[token.start..token.end]);
                    cursor = token.end;
                }
                assert_eq!(cursor, line.len());
                assert_eq!(rebuilt, line);
            }
        }
    }

    #[test]
    fn verilog_keywords_types_and_literals() {
        let line = "module m; wire [7:0] a; reg b; assign b = a[0] & 8'hFF;";
        let tokens = kinds(line, HdlLanguage::Verilog);
        assert!(tokens.contains(&(TokenKind::Keyword, "module")));
        assert!(tokens.contains(&(TokenKind::Type, "wire")));
        assert!(tokens.contains(&(TokenKind::Type, "reg")));
        assert!(tokens.contains(&(TokenKind::Keyword, "assign")));
        assert!(tokens.contains(&(TokenKind::Number, "8'hFF")));
        assert!(tokens.contains(&(TokenKind::Operator, "&")));
        assert!(tokens.contains(&(TokenKind::Punctuation, "[")));
        assert!(tokens.contains(&(TokenKind::Identifier, "m")));
    }

    #[test]
    fn vhdl_keywords_types_and_comments() {
        let line = "signal q : std_logic_vector(3 downto 0); -- counter";
        let tokens = kinds(line, HdlLanguage::Vhdl);
        assert!(tokens.contains(&(TokenKind::Keyword, "signal")));
        assert!(tokens.contains(&(TokenKind::Type, "std_logic_vector")));
        assert!(tokens.contains(&(TokenKind::Keyword, "downto")));
        assert!(tokens.contains(&(TokenKind::Comment, "-- counter")));
        let line = "q <= a and b;";
        let tokens = kinds(line, HdlLanguage::Vhdl);
        assert!(tokens.contains(&(TokenKind::Operator, "<=")));
        assert!(tokens.contains(&(TokenKind::Keyword, "and")));
    }

    #[test]
    fn strings_and_block_comments() {
        let tokens = kinds(
            "assign s = \"a\\\"b\"; /* x */ wire w;",
            HdlLanguage::Verilog,
        );
        assert!(tokens.contains(&(TokenKind::String, "\"a\\\"b\"")));
        assert!(tokens.contains(&(TokenKind::Comment, "/* x */")));
        assert!(tokens.contains(&(TokenKind::Type, "wire")));
        let tokens = kinds("/* unterminated", HdlLanguage::Verilog);
        assert_eq!(tokens, vec![(TokenKind::Comment, "/* unterminated")]);
    }

    #[test]
    fn language_specific_comments_are_respected() {
        // `--` is a comment in VHDL but an operator pair in Verilog.
        let vhdl = kinds("a -- b", HdlLanguage::Vhdl);
        assert!(vhdl.contains(&(TokenKind::Comment, "-- b")));
        let verilog = kinds("a -- b", HdlLanguage::Verilog);
        assert!(!verilog.iter().any(|(kind, _)| *kind == TokenKind::Comment));
        // `//` is a comment in Verilog but not in VHDL.
        let vhdl = kinds("a // b", HdlLanguage::Vhdl);
        assert!(!vhdl.iter().any(|(kind, _)| *kind == TokenKind::Comment));
        let verilog = kinds("a // b", HdlLanguage::Verilog);
        assert!(verilog.contains(&(TokenKind::Comment, "// b")));
    }

    #[test]
    fn multi_character_operators() {
        let tokens = kinds(
            "a <= b; c == d; e != f; g && h; i << 2;",
            HdlLanguage::Generic,
        );
        for op in ["<=", "==", "!=", "&&", "<<"] {
            assert!(tokens.contains(&(TokenKind::Operator, op)), "missing {op}");
        }
    }

    #[test]
    fn line_splitting_and_counts() {
        assert_eq!(split_lines("a\nb\nc"), vec!["a", "b", "c"]);
        assert_eq!(split_lines("a\r\nb\r\n"), vec!["a", "b"]);
        assert_eq!(split_lines(""), vec![""]);
        assert_eq!(line_count(""), 1);
        assert_eq!(line_count("a\nb"), 2);
        assert_eq!(line_count("a\n"), 1);
    }

    #[test]
    fn visible_range_is_clamped() {
        assert_eq!(visible_range(0, 10, 100), 0..10);
        assert_eq!(visible_range(95, 10, 100), 95..100);
        assert_eq!(visible_range(200, 10, 100), 100..100);
        assert_eq!(visible_range(10, 0, 100), 10..10);
        assert_eq!(visible_range(0, 10, 0), 0..0);
    }

    #[test]
    fn gutter_and_line_height_derive_from_theme() {
        let t = theme();
        let w1 = gutter_width(&t, 9);
        let w2 = gutter_width(&t, 10);
        let w3 = gutter_width(&t, 1000);
        assert!(w1 < w2);
        assert!(w2 < w3);
        assert_eq!(line_height(&t), t.sizes.sm * 1.5);
    }

    #[test]
    fn token_colors_use_theme_tokens() {
        let t = theme();
        assert_eq!(token_color(&t, TokenKind::Keyword), t.tokens.accent);
        assert_eq!(token_color(&t, TokenKind::Type), t.tokens.info);
        assert_eq!(token_color(&t, TokenKind::Number), t.tokens.warn);
        assert_eq!(token_color(&t, TokenKind::String), t.tokens.ok);
        assert_eq!(token_color(&t, TokenKind::Comment), t.tokens.ink3);
        assert_eq!(token_color(&t, TokenKind::Identifier), t.tokens.ink);
    }

    #[test]
    fn labels_use_i18n_defaults() {
        let zh = HdlLabels::from_lang(Language::Zh);
        assert_eq!(zh.empty, t(Language::Zh, "palette.empty"));
        let en = HdlLabels::from_lang(Language::En);
        assert_eq!(en.empty, t(Language::En, "palette.empty"));
    }
}
