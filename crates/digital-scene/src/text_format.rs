//! Text markup parser and formatters (EDIT-20 / I18N-06).
//!
//! Port of `de.neemann.digital.draw.graphics.text.Parser` and the
//! `PlainTextFormatter`, `LaTeXFormatter` and `SVGFormatter` classes of the
//! reference implementation (master `d4f2825`).
//!
//! Supported markup:
//!
//! * `~x` / `~{...}`: overline
//! * `_x` / `_{...}`: subscript
//! * `^x` / `^{...}`: superscript
//! * `$...$`: math (italic) decoration
//! * `\` escapes `\\`, `\^`, `\_`; `\sum`, `\prod`, `\wedge`, `\vee`,
//!   `\neg`, `\oplus`, `\odot`, `\pm`, `\mp`, `\div`, `\cdot`, `\times`,
//!   `\otimes` map to Unicode symbols; unknown commands stay literal
//! * `{}` (empty braces) is ignored
//!
//! Parsing quirks of the Java implementation are preserved (for example a
//! known command at the very end of the input raises `unexpected EOF`).

use std::fmt;

/// Decoration style of a [`Text::Decorate`] node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextStyle {
    Normal,
    Overline,
    Math,
}

impl TextStyle {
    fn name(self) -> &'static str {
        match self {
            TextStyle::Normal => "NORMAL",
            TextStyle::Overline => "OVERLINE",
            TextStyle::Math => "MATH",
        }
    }
}

/// Parsed text tree (mirrors `draw.graphics.text.text.*`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    Simple(String),
    Blank,
    Character(char),
    Sentence(Vec<Text>),
    Decorate {
        style: TextStyle,
        content: Box<Text>,
    },
    Index {
        var: Box<Text>,
        sub: Option<Box<Text>>,
        sup: Option<Box<Text>>,
    },
}

impl Text {
    fn simple(text: impl Into<String>) -> Option<Text> {
        let trimmed = text.into().trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(Text::Simple(trimmed))
        }
    }

    fn sentence(items: Vec<Text>) -> Text {
        if items.len() == 1 {
            items.into_iter().next().expect("one item")
        } else {
            Text::Sentence(items)
        }
    }

    fn decorate(content: Text, style: TextStyle) -> Text {
        if style == TextStyle::Normal {
            content
        } else {
            Text::Decorate {
                style,
                content: Box::new(content),
            }
        }
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Text::Simple(text) => f.write_str(text),
            Text::Blank => f.write_str(" "),
            Text::Character(c) => write!(f, "{c}"),
            Text::Sentence(items) => {
                for item in items {
                    write!(f, "{item}")?;
                }
                Ok(())
            }
            Text::Decorate { style, content } => {
                write!(f, "Decorate{{{content}, {}}}", style.name())
            }
            Text::Index { var, sub, sup } => {
                write!(f, "{var}")?;
                if let Some(sup) = sup {
                    write!(f, "^{{{sup}}}")?;
                }
                if let Some(sub) = sub {
                    write!(f, "_{{{sub}}}")?;
                }
                Ok(())
            }
        }
    }
}

/// Parse error with the Java `ParseException` message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError {
    message: String,
}

impl ParseError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ParseError {}

fn trim_java(text: &str) -> &str {
    text.trim_matches(|c: char| c <= ' ')
}

fn command_char(command: &str) -> Option<char> {
    Some(match command {
        "sum" => '∑',
        "prod" => '∏',
        "wedge" => '∧',
        "vee" => '∨',
        "neg" => '¬',
        "oplus" => '⊕',
        "odot" => '⊙',
        "pm" => '±',
        "mp" => '∓',
        "div" => '÷',
        "cdot" => '·',
        "times" => '×',
        "otimes" => '⊗',
        _ => return None,
    })
}

fn last_is_blank(sentence: &[Text]) -> bool {
    sentence
        .last()
        .is_none_or(|item| matches!(item, Text::Blank))
}

fn add_to(existing: Option<Text>, value: Text) -> Text {
    match existing {
        None => value,
        Some(Text::Sentence(mut items)) => {
            items.push(value);
            Text::Sentence(items)
        }
        Some(other) => Text::Sentence(vec![other, value]),
    }
}

fn add_index(sentence: &mut Vec<Text>, is_super: bool, value: Text) -> Result<(), ParseError> {
    let Some(last) = sentence.pop() else {
        return Err(ParseError::new("no previous text element"));
    };
    let (var, mut sub, mut sup) = match last {
        Text::Index { var, sub, sup } => (var, sub, sup),
        other => (Box::new(other), None, None),
    };
    if is_super {
        sup = Some(Box::new(add_to(sup.map(|b| *b), value)));
    } else {
        sub = Some(Box::new(add_to(sub.map(|b| *b), value)));
    }
    sentence.push(Text::Index { var, sub, sup });
    Ok(())
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(text: &str) -> Self {
        Self {
            chars: trim_java(text).chars().collect(),
            pos: 0,
        }
    }

    fn has_more(&self) -> bool {
        self.pos < self.chars.len()
    }

    fn peek(&self) -> Result<char, ParseError> {
        self.chars
            .get(self.pos)
            .copied()
            .ok_or_else(|| ParseError::new("unexpected EOF"))
    }

    fn get(&mut self) -> Result<char, ParseError> {
        let c = self.peek()?;
        self.pos += 1;
        Ok(c)
    }

    fn expect(&mut self, expected: char) -> Result<(), ParseError> {
        if self.get()? != expected {
            return Err(ParseError::new(format!("unexpected token {expected}")));
        }
        Ok(())
    }

    fn is_normal(c: char) -> bool {
        c.is_ascii_alphanumeric()
    }

    fn read_word(&mut self) -> String {
        let mut out = String::new();
        while self.has_more() {
            let Ok(c) = self.peek() else {
                break;
            };
            if !Self::is_normal(c) {
                break;
            }
            out.push(c);
            self.pos += 1;
        }
        out
    }

    fn parse(&mut self) -> Result<Text, ParseError> {
        self.parse_until('\0')
    }

    fn parse_until(&mut self, end: char) -> Result<Text, ParseError> {
        let mut sentence: Vec<Text> = Vec::new();
        while self.has_more() && self.peek()? != end {
            let c = self.peek()?;
            match c {
                ' ' | '\n' | '\r' | '\t' => {
                    self.get()?;
                    if !last_is_blank(&sentence) {
                        sentence.push(Text::Blank);
                    }
                }
                '~' => {
                    self.get()?;
                    let content = self.parse_brace()?;
                    sentence.push(Text::decorate(content, TextStyle::Overline));
                }
                '$' => {
                    self.get()?;
                    let content = self.parse_until('$')?;
                    sentence.push(Text::decorate(content, TextStyle::Math));
                }
                '_' => {
                    self.get()?;
                    let sub = self.parse_brace()?;
                    add_index(&mut sentence, false, sub)?;
                }
                '{' => {
                    self.get()?;
                    self.expect('}')?;
                }
                '^' => {
                    self.get()?;
                    let sup = self.parse_brace()?;
                    add_index(&mut sentence, true, sup)?;
                }
                '\\' => {
                    self.get()?;
                    let next = self.peek()?;
                    match next {
                        '\\' | '^' | '_' => {
                            let ch = self.get()?;
                            sentence.push(Text::Character(ch));
                        }
                        _ => {
                            let command = self.read_word();
                            match command_char(&command) {
                                Some(ch) => {
                                    sentence.push(Text::Character(ch));
                                    if self.peek()? == ' ' {
                                        self.get()?;
                                    }
                                }
                                None => {
                                    if let Some(simple) = Text::simple(format!("\\{command}")) {
                                        sentence.push(simple);
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {
                    if Self::is_normal(c) {
                        let word = self.read_word();
                        if let Some(simple) = Text::simple(word) {
                            sentence.push(simple);
                        }
                    } else {
                        self.get()?;
                        sentence.push(Text::Character(c));
                    }
                }
            }
        }
        if end != '\0' {
            self.expect(end)?;
        } else if self.pos != self.chars.len() {
            return Err(ParseError::new("EOF expected"));
        }
        Ok(Text::sentence(sentence))
    }

    fn parse_brace(&mut self) -> Result<Text, ParseError> {
        if self.peek()? == '{' {
            self.get()?;
            self.parse_until('}')
        } else {
            Ok(Text::Simple(self.read_word()))
        }
    }
}

/// Parses markup text into a [`Text`] tree.
pub fn parse(text: &str) -> Result<Text, ParseError> {
    Parser::new(text).parse()
}

/// Formats a parsed text as plain text (Java `PlainTextFormatter` with the
/// default Unicode `not` symbol `¬`).
pub fn format_plain(text: &Text) -> String {
    format_plain_with_not(text, "¬")
}

/// Formats a parsed text as plain text using a custom negation prefix
/// (`FormatToExpression.getNot()` in the Java implementation).
pub fn format_plain_with_not(text: &Text, not: &str) -> String {
    match text {
        Text::Simple(s) => s.clone(),
        Text::Blank => " ".to_string(),
        Text::Character(c) => c.to_string(),
        Text::Decorate { style, content } => match style {
            TextStyle::Overline => {
                let inner = format_plain_with_not(content, not);
                if matches!(**content, Text::Simple(_) | Text::Index { .. }) {
                    format!("{not}{inner}")
                } else {
                    format!("{not}({inner})")
                }
            }
            TextStyle::Math | TextStyle::Normal => format_plain_with_not(content, not),
        },
        Text::Index { var, sub, sup } => {
            let mut out = format_plain_with_not(var, not);
            if let Some(sub) = sub {
                out.push_str(&format_plain_with_not(sub, not));
            }
            if let Some(sup) = sup {
                out.push_str(&format_plain_with_not(sup, not));
            }
            out
        }
        Text::Sentence(items) => items
            .iter()
            .map(|item| format_plain_with_not(item, not))
            .collect(),
    }
}

/// Formats a parsed text as LaTeX (Java `LaTeXFormatter`).
pub fn format_latex(text: &Text) -> String {
    format_latex_inner(text, false)
}

fn format_latex_inner(text: &Text, math_mode: bool) -> String {
    match text {
        Text::Simple(s) => s.clone(),
        Text::Blank => " ".to_string(),
        Text::Character(c) => latex_character(*c, math_mode),
        Text::Decorate { style, content } => match style {
            TextStyle::Math => {
                if math_mode {
                    format_latex_inner(content, true)
                } else {
                    format!("${}$", format_latex_inner(content, true))
                }
            }
            TextStyle::Overline => {
                if math_mode {
                    format!("\\overline{{{}}}", format_latex_inner(content, true))
                } else if matches!(**content, Text::Index { .. }) {
                    format!("$\\overline{{{}}}$", format_latex_inner(content, true))
                } else {
                    format!(
                        "$\\overline{{\\mbox{{{}}}}}$",
                        format_latex_inner(content, true)
                    )
                }
            }
            TextStyle::Normal => format_latex_inner(content, math_mode),
        },
        Text::Index { var, sub, sup } => {
            let mut out = format_latex_inner(var, true);
            if let Some(sup) = sup {
                out.push('^');
                out.push_str(&latex_brace(&format_latex_inner(sup, true)));
            }
            if let Some(sub) = sub {
                out.push('_');
                out.push_str(&latex_brace(&format_latex_inner(sub, true)));
            }
            if math_mode { out } else { format!("${out}$") }
        }
        Text::Sentence(items) => items
            .iter()
            .map(|item| format_latex_inner(item, math_mode))
            .collect(),
    }
}

fn latex_character(c: char, in_math: bool) -> String {
    match c {
        '\u{00AC}' => {
            if in_math {
                "\\neg{}".to_string()
            } else {
                "$\\neg{}$".to_string()
            }
        }
        '\u{2265}' => {
            if in_math {
                "\\geq\\!\\!{}".to_string()
            } else {
                "$\\geq\\!\\!{}$".to_string()
            }
        }
        '<' => {
            if in_math {
                "<".to_string()
            } else {
                "\\textless{}".to_string()
            }
        }
        '>' => {
            if in_math {
                ">".to_string()
            } else {
                "\\textgreater{}".to_string()
            }
        }
        '&' => {
            if in_math {
                "\\ &\\ ".to_string()
            } else {
                "&".to_string()
            }
        }
        '|' => {
            if in_math {
                "\\ |\\ ".to_string()
            } else {
                "|".to_string()
            }
        }
        '_' => "\\_".to_string(),
        '\\' => "\\\\".to_string(),
        '∑' => {
            if in_math {
                "\\sum ".to_string()
            } else {
                "$\\sum$".to_string()
            }
        }
        '∏' => {
            if in_math {
                "\\prod ".to_string()
            } else {
                "$\\prod$".to_string()
            }
        }
        '∧' => {
            if in_math {
                "\\wedge ".to_string()
            } else {
                "$\\wedge$".to_string()
            }
        }
        '∨' => {
            if in_math {
                "\\vee ".to_string()
            } else {
                "$\\vee$".to_string()
            }
        }
        other => other.to_string(),
    }
}

fn latex_brace(formatted: &str) -> String {
    if formatted.encode_utf16().count() == 1 {
        formatted.to_string()
    } else {
        format!("{{{formatted}}}")
    }
}

/// Formats a parsed text as SVG `<tspan>` markup (Java `SVGFormatter`).
pub fn format_svg(text: &Text) -> String {
    format_svg_inner(text, false)
}

fn format_svg_inner(text: &Text, math_mode: bool) -> String {
    match text {
        Text::Simple(s) => s.clone(),
        Text::Blank => " ".to_string(),
        Text::Character(c) => escape_xml_char(*c),
        Text::Decorate { style, content } => match style {
            TextStyle::Math => {
                if math_mode {
                    format_svg_inner(content, true)
                } else {
                    format!(
                        "<tspan style=\"font-style:italic;\">{}</tspan>",
                        format_svg_inner(content, true)
                    )
                }
            }
            TextStyle::Overline => format!(
                "<tspan style=\"text-decoration:overline;\">{}</tspan>",
                format_svg_inner(content, math_mode)
            ),
            TextStyle::Normal => format_svg_inner(content, math_mode),
        },
        Text::Index { var, sub, sup } => {
            let mut out = format_svg_inner(var, true);
            if let Some(sub) = sub {
                out.push_str(&format!(
                    "<tspan style=\"font-size:80%;baseline-shift:sub;\">{}</tspan>",
                    format_svg_inner(sub, math_mode)
                ));
            }
            if let Some(sup) = sup {
                out.push_str(&format!(
                    "<tspan style=\"font-size:80%;baseline-shift:super;\">{}</tspan>",
                    format_svg_inner(sup, math_mode)
                ));
            }
            out
        }
        Text::Sentence(items) => items
            .iter()
            .map(|item| format_svg_inner(item, math_mode))
            .collect(),
    }
}

fn escape_xml_char(c: char) -> String {
    match c {
        '&' => "&amp;".to_string(),
        '<' => "&lt;".to_string(),
        '>' => "&gt;".to_string(),
        '"' => "&quot;".to_string(),
        other => other.to_string(),
    }
}

fn escape_xml_text(text: &str) -> String {
    text.chars().map(escape_xml_char).collect()
}

/// Parses `text` and formats it as plain text; on a parse error the raw input
/// is returned unchanged (Java `GraphicsFormatter` fallback).
pub fn format_plain_str(text: &str) -> String {
    match parse(text) {
        Ok(parsed) => format_plain(&parsed),
        Err(_) => text.to_string(),
    }
}

/// Parses `text` and formats it as LaTeX; on a parse error the raw input is
/// returned unchanged.
pub fn format_latex_str(text: &str) -> String {
    match parse(text) {
        Ok(parsed) => format_latex(&parsed),
        Err(_) => text.to_string(),
    }
}

/// Parses `text` and formats it as SVG; on a parse error the raw input is
/// XML-escaped.
pub fn format_svg_str(text: &str) -> String {
    match parse(text) {
        Ok(parsed) => format_svg(&parsed),
        Err(_) => escape_xml_text(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_overline_sub_and_sup() {
        let text = parse("~Q_{n+1}^1").unwrap();
        assert_eq!(format_plain(&text), "¬Qn+11");
        assert_eq!(format_latex(&text), "$\\overline{Q}^1_{n+1}$");
        assert_eq!(
            format_svg(&text),
            "<tspan style=\"text-decoration:overline;\">Q</tspan>\
             <tspan style=\"font-size:80%;baseline-shift:sub;\">n+1</tspan>\
             <tspan style=\"font-size:80%;baseline-shift:super;\">1</tspan>"
        );
    }

    #[test]
    fn whitespace_collapses_and_commands_work() {
        let text = parse("  a   b  ").unwrap();
        assert_eq!(format_plain(&text), "a b");
        let text = parse("\\sum x_i").unwrap();
        assert_eq!(format_plain(&text), "∑xi");
        assert_eq!(format_latex(&text), "$\\sum$$x_i$");
        let text = parse("\\neg A").unwrap();
        assert_eq!(format_plain(&text), "¬A");
        assert_eq!(format_latex(&text), "$\\neg{}$A");
    }

    #[test]
    fn parse_errors_match_java_messages() {
        assert_eq!(
            parse("_a").unwrap_err().message(),
            "no previous text element"
        );
        assert_eq!(parse("$x").unwrap_err().message(), "unexpected EOF");
        assert_eq!(parse("{x}").unwrap_err().message(), "unexpected token }");
        assert_eq!(parse("\\sum").unwrap_err().message(), "unexpected EOF");
        assert_eq!(parse("a\\").unwrap_err().message(), "unexpected EOF");
        assert_eq!(parse("~").unwrap_err().message(), "unexpected EOF");
    }
}
