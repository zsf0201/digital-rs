//! Text markup AST, parser and formatters (`draw/graphics/text`).

use super::Expression;
use super::format::FormatToExpression;
use crate::error::ParseError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecorateStyle {
    Normal,
    Overline,
    Math,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Text {
    Simple(String),
    Blank,
    Character(char),
    Decorate {
        content: Box<Text>,
        style: DecorateStyle,
    },
    Index {
        var: Box<Text>,
        super_script: Option<Box<Text>>,
        sub_script: Option<Box<Text>>,
    },
    Sentence(Vec<Text>),
}

impl Text {
    pub fn simple(s: impl Into<String>) -> Text {
        Text::Simple(s.into().trim().to_string())
    }

    pub fn sentence(items: Vec<Text>) -> Text {
        Text::Sentence(items)
    }

    pub fn simplify(self) -> Option<Text> {
        match self {
            Text::Simple(s) => {
                if s.is_empty() {
                    None
                } else {
                    Some(Text::Simple(s))
                }
            }
            Text::Sentence(items) => {
                let mut out = Vec::new();
                for t in items {
                    if let Some(t) = t.simplify() {
                        out.push(t);
                    }
                }
                match out.len() {
                    0 => None,
                    1 => Some(out.pop().unwrap()),
                    _ => Some(Text::Sentence(out)),
                }
            }
            Text::Decorate { content, style } => {
                if style == DecorateStyle::Normal {
                    content.simplify()
                } else {
                    Some(Text::Decorate { content, style })
                }
            }
            Text::Index {
                var,
                super_script,
                sub_script,
            } => {
                if super_script.is_none() && sub_script.is_none() {
                    var.simplify()
                } else {
                    Some(Text::Index {
                        var,
                        super_script,
                        sub_script,
                    })
                }
            }
            other => Some(other),
        }
    }

    pub fn sentence_size(&self) -> usize {
        match self {
            Text::Sentence(v) => v.len(),
            _ => 0,
        }
    }

    pub fn last_is_blank(&self) -> bool {
        match self {
            Text::Sentence(v) => v.last().map(|t| matches!(t, Text::Blank)).unwrap_or(true),
            _ => false,
        }
    }
}

fn sentence_add(items: &mut Vec<Text>, t: Option<Text>) {
    if let Some(t) = t {
        items.push(t);
    }
}

fn index_add(existing: Option<Box<Text>>, b: Text) -> Box<Text> {
    match existing {
        None => Box::new(b),
        Some(mut e) => {
            if let Text::Sentence(ref mut v) = *e {
                v.push(b);
                e
            } else {
                Box::new(Text::Sentence(vec![*e, b]))
            }
        }
    }
}

fn sentence_get_index(items: &mut Vec<Text>) -> Result<&mut Text, ParseError> {
    if items.is_empty() {
        return Err(ParseError::new("no previous text element"));
    }
    let last = items.len() - 1;
    if !matches!(items[last], Text::Index { .. }) {
        let old = std::mem::replace(&mut items[last], Text::Blank);
        items[last] = Text::Index {
            var: Box::new(old),
            super_script: None,
            sub_script: None,
        };
    }
    Ok(&mut items[last])
}

const COMMANDS: &[(&str, char)] = &[
    ("sum", '∑'),
    ("prod", '∏'),
    ("wedge", '∧'),
    ("vee", '∨'),
    ("neg", '¬'),
    ("oplus", '⊕'),
    ("odot", '⊙'),
    ("pm", '±'),
    ("mp", '∓'),
    ("div", '÷'),
    ("cdot", '·'),
    ("times", '×'),
    ("otimes", '⊗'),
];

/// Text markup parser (`draw/graphics/text/Parser`).
pub struct TextParser {
    chars: Vec<char>,
    pos: usize,
}

impl TextParser {
    pub fn new(text: &str) -> Self {
        TextParser {
            chars: text.trim().chars().collect(),
            pos: 0,
        }
    }

    pub fn parse(&mut self) -> Result<Text, ParseError> {
        self.parse_until('\0')
    }

    fn peek(&self) -> Result<char, ParseError> {
        if self.pos >= self.chars.len() {
            Err(ParseError::new("unexpected EOF"))
        } else {
            Ok(self.chars[self.pos])
        }
    }

    fn get(&mut self) -> Result<char, ParseError> {
        let c = self.peek()?;
        self.pos += 1;
        Ok(c)
    }

    fn has_more(&self) -> bool {
        self.pos < self.chars.len()
    }

    fn expect(&mut self, c: char) -> Result<(), ParseError> {
        if self.get()? != c {
            return Err(ParseError::new(format!("unexpected token {c}")));
        }
        Ok(())
    }

    fn is_normal(c: char) -> bool {
        c.is_ascii_alphanumeric()
    }

    fn read_word(&mut self) -> String {
        let mut s = String::new();
        while self.has_more() && Self::is_normal(self.chars[self.pos]) {
            s.push(self.chars[self.pos]);
            self.pos += 1;
        }
        s
    }

    fn parse_until(&mut self, end_char: char) -> Result<Text, ParseError> {
        let mut items: Vec<Text> = Vec::new();
        while self.has_more() && self.peek()? != end_char {
            match self.peek()? {
                ' ' | '\n' | '\r' | '\t' => {
                    self.get()?;
                    let last_blank = items
                        .last()
                        .map(|t| matches!(t, Text::Blank))
                        .unwrap_or(true);
                    if !last_blank {
                        items.push(Text::Blank);
                    }
                }
                '~' => {
                    self.get()?;
                    let inner = self.parse_brace()?;
                    items.push(Text::Decorate {
                        content: Box::new(inner),
                        style: DecorateStyle::Overline,
                    });
                }
                '$' => {
                    self.get()?;
                    let inner = self.parse_until('$')?;
                    items.push(Text::Decorate {
                        content: Box::new(inner),
                        style: DecorateStyle::Math,
                    });
                }
                '_' => {
                    self.get()?;
                    let inner = self.parse_brace()?;
                    let idx = sentence_get_index(&mut items)?;
                    if let Text::Index { sub_script, .. } = idx {
                        *sub_script = Some(index_add(sub_script.take(), inner));
                    }
                }
                '{' => {
                    self.get()?;
                    self.expect('}')?;
                }
                '^' => {
                    self.get()?;
                    let inner = self.parse_brace()?;
                    let idx = sentence_get_index(&mut items)?;
                    if let Text::Index { super_script, .. } = idx {
                        *super_script = Some(index_add(super_script.take(), inner));
                    }
                }
                '\\' => {
                    self.get()?;
                    let p = self.peek()?;
                    match p {
                        '\\' | '^' | '_' => {
                            let c = self.get()?;
                            items.push(Text::Character(c));
                        }
                        _ => {
                            let command = self.read_word();
                            if let Some((_, ch)) = COMMANDS.iter().find(|(n, _)| *n == command) {
                                items.push(Text::Character(*ch));
                                if self.has_more() && self.peek()? == ' ' {
                                    self.get()?;
                                }
                            } else {
                                items.push(Text::simple(format!("\\{command}")));
                            }
                        }
                    }
                }
                c => {
                    if Self::is_normal(c) {
                        let w = self.read_word();
                        sentence_add(&mut items, Text::simple(w).simplify());
                    } else {
                        let c = self.get()?;
                        items.push(Text::Character(c));
                    }
                }
            }
        }
        if end_char != '\0' {
            self.expect(end_char)?;
        } else if self.pos != self.chars.len() {
            return Err(ParseError::new("EOF expected"));
        }
        Ok(Text::Sentence(items).simplify().unwrap_or(Text::Blank))
    }

    fn parse_brace(&mut self) -> Result<Text, ParseError> {
        if self.peek()? == '{' {
            self.get()?;
            self.parse_until('}')
        } else {
            let w = self.read_word();
            Ok(Text::simple(w))
        }
    }
}

/// `ExpressionToText`: converts an expression to the text AST.
pub struct ExpressionToText {
    format_identifiers: bool,
}

impl Default for ExpressionToText {
    fn default() -> Self {
        ExpressionToText {
            format_identifiers: true,
        }
    }
}

impl ExpressionToText {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_format_identifiers(&mut self, format_identifiers: bool) -> &mut Self {
        self.format_identifiers = format_identifiers;
        self
    }

    pub fn create_text(&self, expression: &Expression, format: FormatToExpression) -> Text {
        match expression {
            Expression::Variable(ident) => self.format_ident(ident),
            Expression::Constant(v) => Text::simple(format.constant(*v)),
            Expression::And(es) => self.create_operation_text(es, format.and_string(), format),
            Expression::Or(es) => self.create_operation_text(es, format.or_string(), format),
            Expression::XOr(es) => self.create_operation_text(es, format.xor_string(), format),
            Expression::Not { expr, .. } => Text::Decorate {
                content: Box::new(self.create_text(expr, format)),
                style: DecorateStyle::Overline,
            },
            Expression::Named { name, expr } => {
                let mut items = Vec::new();
                items.push(self.format_ident(name));
                items.push(Text::Blank);
                items.push(Text::simple(format.equal_string()));
                items.push(Text::Blank);
                items.push(self.create_text(expr, format));
                Text::Sentence(items)
            }
        }
    }

    fn format_ident(&self, ident: &str) -> Text {
        if self.format_identifiers {
            let mut p = TextParser::new(ident);
            p.parse().unwrap_or_else(|_| Text::simple(ident))
        } else {
            Text::simple(ident)
        }
    }

    fn create_operation_text(
        &self,
        exprs: &[Expression],
        op_string: &str,
        format: FormatToExpression,
    ) -> Text {
        let mut items: Vec<Text> = Vec::new();
        for e in exprs {
            if !items.is_empty() {
                items.push(Text::Blank);
                if !op_string.is_empty() {
                    items.push(Text::simple(op_string));
                    items.push(Text::Blank);
                }
            }
            if matches!(
                e,
                Expression::And(_) | Expression::Or(_) | Expression::XOr(_)
            ) {
                items.push(Text::simple("("));
                items.push(self.create_text(e, format));
                items.push(Text::simple(")"));
            } else {
                items.push(self.create_text(e, format));
            }
        }
        Text::Sentence(items)
    }
}

/// `PlainTextFormatter`.
pub fn format_plain_text(text: &Text, format: FormatToExpression) -> String {
    match text {
        Text::Simple(s) => s.clone(),
        Text::Blank => " ".to_string(),
        Text::Character(c) => c.to_string(),
        Text::Decorate { content, style } => match style {
            DecorateStyle::Overline => {
                let inner = format_plain_text(content, format);
                if matches!(**content, Text::Simple(_) | Text::Index { .. }) {
                    format!("{}{}", format.not_string(), inner)
                } else {
                    format!("{}({})", format.not_string(), inner)
                }
            }
            _ => format_plain_text(content, format),
        },
        Text::Index {
            var,
            super_script,
            sub_script,
        } => {
            let mut s = format_plain_text(var, format);
            if let Some(sub) = sub_script {
                s.push_str(&format_plain_text(sub, format));
            }
            if let Some(sup) = super_script {
                s.push_str(&format_plain_text(sup, format));
            }
            s
        }
        Text::Sentence(items) => items
            .iter()
            .map(|t| format_plain_text(t, format))
            .collect::<String>(),
    }
}

/// `LaTeXFormatter`.
pub fn format_latex_expression(exp: &Expression) -> String {
    let text = ExpressionToText::new().create_text(exp, FormatToExpression::Latex);
    format_latex_inner(&text, true)
}

pub fn format_latex_text(text: &Text) -> String {
    format_latex_inner(text, false)
}

fn format_latex_inner(text: &Text, math_mode: bool) -> String {
    match text {
        Text::Simple(s) => s.clone(),
        Text::Blank => " ".to_string(),
        Text::Character(c) => latex_character(*c, math_mode),
        Text::Decorate { content, style } => match style {
            DecorateStyle::Math => {
                if math_mode {
                    format_latex_inner(content, true)
                } else {
                    format!("${}$", format_latex_inner(content, true))
                }
            }
            DecorateStyle::Overline => {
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
            DecorateStyle::Normal => format_latex_inner(content, math_mode),
        },
        Text::Index {
            var,
            super_script,
            sub_script,
        } => {
            let mut s = format_latex_inner(var, true);
            if let Some(sup) = super_script {
                s.push('^');
                s.push_str(&brace(&format_latex_inner(sup, true)));
            }
            if let Some(sub) = sub_script {
                s.push('_');
                s.push_str(&brace(&format_latex_inner(sub, true)));
            }
            if math_mode { s } else { format!("${s}$") }
        }
        Text::Sentence(items) => items
            .iter()
            .map(|t| format_latex_inner(t, math_mode))
            .collect::<String>(),
    }
}

fn brace(s: &str) -> String {
    if s.chars().count() == 1 {
        s.to_string()
    } else {
        format!("{{{s}}}")
    }
}

fn latex_character(c: char, in_math: bool) -> String {
    match c {
        '¬' => {
            if in_math {
                "\\neg{}".to_string()
            } else {
                "$\\neg{}$".to_string()
            }
        }
        '≥' => {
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
