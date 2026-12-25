//! Boolean expression parser (`analyse/parser`).

use super::Expression;
use crate::error::ParseError;

/// A parse error together with its source position.
///
/// `offset` is a 0-based character offset into the parsed text, `line` and
/// `column` are 1-based, and `length` is the number of characters of the
/// offending token (0 at end of input).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseErrorAt {
    pub message: String,
    pub offset: usize,
    pub line: usize,
    pub column: usize,
    pub length: usize,
}

impl ParseErrorAt {
    /// Returns the source line containing the error followed by a caret line
    /// pointing at the offending token. Tabs are rendered as single spaces so
    /// the caret stays aligned.
    pub fn snippet(&self, source: &str) -> String {
        let line_text = source
            .lines()
            .nth(self.line.saturating_sub(1))
            .unwrap_or("")
            .replace('\t', " ");
        let col = self.column.saturating_sub(1);
        let line_len = line_text.chars().count();
        let mut caret = String::new();
        for _ in 0..col.min(line_len) {
            caret.push(' ');
        }
        let width = self.length.max(1).min(line_len.saturating_sub(col).max(1));
        for _ in 0..width {
            caret.push('^');
        }
        format!("{line_text}\n{caret}")
    }
}

impl std::fmt::Display for ParseErrorAt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} (line {}, column {})",
            self.message, self.line, self.column
        )
    }
}

impl std::error::Error for ParseErrorAt {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Unknown,
    Ident,
    And,
    Or,
    Not,
    Xor,
    Open,
    Close,
    One,
    Zero,
    Eof,
    Comma,
    Equal,
    NotEqual,
    PostNot,
}

impl Token {
    fn name(self) -> &'static str {
        match self {
            Token::Unknown => "UNKNOWN",
            Token::Ident => "IDENT",
            Token::And => "AND",
            Token::Or => "OR",
            Token::Not => "NOT",
            Token::Xor => "XOR",
            Token::Open => "OPEN",
            Token::Close => "CLOSE",
            Token::One => "ONE",
            Token::Zero => "ZERO",
            Token::Eof => "EOF",
            Token::Comma => "COMMA",
            Token::Equal => "EQUAL",
            Token::NotEqual => "NOTEQUAL",
            Token::PostNot => "POSTNOT",
        }
    }
}

struct Tokenizer {
    chars: Vec<char>,
    pos: usize,
    builder: String,
    token: Token,
    is_token: bool,
    unread: Option<char>,
    token_start: usize,
    token_len: usize,
}

impl Tokenizer {
    fn new(text: &str) -> Self {
        Tokenizer {
            chars: text.chars().collect(),
            pos: 0,
            builder: String::new(),
            token: Token::Unknown,
            is_token: false,
            unread: None,
            token_start: 0,
            token_len: 0,
        }
    }

    fn read_char(&mut self) -> Option<char> {
        if let Some(c) = self.unread.take() {
            return Some(c);
        }
        if self.pos < self.chars.len() {
            let c = self.chars[self.pos];
            self.pos += 1;
            Some(c)
        } else {
            None
        }
    }

    fn unread_char(&mut self, c: Option<char>) {
        self.unread = c;
    }

    fn next(&mut self) -> Token {
        let t = self.peek();
        self.consume();
        t
    }

    fn consume(&mut self) {
        self.is_token = false;
    }

    fn peek(&mut self) -> Token {
        if self.is_token {
            return self.token;
        }
        let mut c = self.read_char();
        while matches!(c, Some(' ' | '\n' | '\r' | '\t')) {
            c = self.read_char();
        }
        self.token_start = if c.is_some() {
            self.pos.saturating_sub(1)
        } else {
            self.pos
        };
        self.token = match c {
            None => Token::Eof,
            Some('0') => Token::Zero,
            Some('1') => Token::One,
            Some('(') => Token::Open,
            Some(')') => Token::Close,
            Some('⊻') | Some('^') => Token::Xor,
            Some('&') => {
                let n = self.read_char();
                if n != Some('&') {
                    self.unread_char(n);
                }
                Token::And
            }
            Some('*') | Some('∧') => Token::And,
            Some('|') => {
                let n = self.read_char();
                if n != Some('|') {
                    self.unread_char(n);
                }
                Token::Or
            }
            Some('+') | Some('#') | Some('∨') => Token::Or,
            Some('¬') | Some('~') | Some('!') => {
                let n = self.read_char();
                if n != Some('=') {
                    self.unread_char(n);
                    Token::Not
                } else {
                    Token::NotEqual
                }
            }
            Some(';') | Some(',') => Token::Comma,
            Some('=') => Token::Equal,
            Some('\'') => Token::PostNot,
            Some(ch) => {
                if is_ident_char(ch) {
                    self.builder.clear();
                    self.builder.push(ch);
                    loop {
                        let n = self.read_char();
                        match n {
                            Some(x) if is_ident_char(x) || x.is_ascii_digit() => {
                                self.builder.push(x);
                            }
                            other => {
                                self.unread_char(other);
                                break;
                            }
                        }
                    }
                    Token::Ident
                } else {
                    self.builder.clear();
                    self.builder.push(ch);
                    Token::Unknown
                }
            }
        };
        let end = if self.unread.is_some() {
            self.pos.saturating_sub(1)
        } else {
            self.pos
        };
        self.token_len = end.saturating_sub(self.token_start);
        self.is_token = true;
        self.token
    }

    fn ident(&self) -> String {
        self.builder.clone()
    }

    fn error(&self, message: impl Into<String>) -> ParseErrorAt {
        let offset = self.token_start.min(self.chars.len());
        let mut line = 1usize;
        let mut column = 1usize;
        for &ch in &self.chars[..offset] {
            if ch == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
        }
        ParseErrorAt {
            message: message.into(),
            offset,
            line,
            column,
            length: self.token_len,
        }
    }

    fn token_string(&self) -> String {
        if self.token == Token::Ident || self.token == Token::Unknown {
            self.builder.clone()
        } else {
            self.token.name().to_string()
        }
    }
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || c == '\\'
}

/// Parses a boolean expression string into one or more expressions.
pub struct Parser {
    tokenizer: Tokenizer,
}

impl Parser {
    pub fn new(expression: &str) -> Self {
        Parser {
            tokenizer: Tokenizer::new(expression),
        }
    }

    /// Parses the expression list, reporting only the error message.
    pub fn parse(&mut self) -> Result<Vec<Expression>, ParseError> {
        self.parse_positioned()
            .map_err(|err| ParseError::new(err.message))
    }

    /// Parses the expression list, reporting the error position as well.
    pub fn parse_positioned(&mut self) -> Result<Vec<Expression>, ParseErrorAt> {
        let mut list = Vec::new();
        loop {
            list.push(self.parse_let()?);
            match self.tokenizer.next() {
                Token::Eof => return Ok(list),
                Token::Comma => {}
                _ => {
                    return Err(self.tokenizer.error(format!(
                        "Unexpected Token {}",
                        self.tokenizer.token_string()
                    )));
                }
            }
        }
    }

    fn parse_let(&mut self) -> Result<Expression, ParseErrorAt> {
        if self.tokenizer.peek() == Token::Ident && self.tokenizer.ident() == "let" {
            self.tokenizer.consume();
            self.consume(Token::Ident)?;
            let name = self.tokenizer.ident();
            self.consume(Token::Equal)?;
            let e = self.parse_or()?;
            return Ok(Expression::named(name, e));
        }
        self.parse_or()
    }

    fn parse_or(&mut self) -> Result<Expression, ParseErrorAt> {
        let mut ex = self.parse_and()?;
        while matches!(self.tokenizer.peek(), Token::Or | Token::Xor) {
            if self.tokenizer.next() == Token::Or {
                let rhs = self.parse_and()?;
                ex = Expression::or([ex, rhs]).unwrap();
            } else {
                let rhs = self.parse_and()?;
                ex = Expression::xor(ex, rhs);
            }
        }
        Ok(ex)
    }

    fn parse_and(&mut self) -> Result<Expression, ParseErrorAt> {
        let mut ex = self.parse_equal()?;
        loop {
            if self.tokenizer.peek() == Token::And {
                self.tokenizer.consume();
                let rhs = self.parse_equal()?;
                ex = Expression::and([ex, rhs]).unwrap();
            } else if is_simple_ex(self.tokenizer.peek()) {
                let rhs = self.parse_equal()?;
                ex = Expression::and([ex, rhs]).unwrap();
            } else {
                return Ok(ex);
            }
        }
    }

    fn parse_equal(&mut self) -> Result<Expression, ParseErrorAt> {
        let mut ex = self.parse_simple_exp()?;
        while matches!(self.tokenizer.peek(), Token::Equal | Token::NotEqual) {
            let tok = self.tokenizer.next();
            let rhs = self.parse_simple_exp()?;
            ex = Expression::xor(ex, rhs);
            if tok == Token::Equal {
                ex = Expression::not(ex);
            }
        }
        Ok(ex)
    }

    fn parse_simple_exp(&mut self) -> Result<Expression, ParseErrorAt> {
        let mut res = match self.tokenizer.next() {
            Token::Not => Expression::not(self.parse_simple_exp()?),
            Token::Open => {
                let e = self.parse_or()?;
                if self.tokenizer.next() != Token::Close {
                    return Err(self.tokenizer.error("Missing closed parenthesis"));
                }
                e
            }
            Token::Ident => Expression::Variable(self.tokenizer.ident()),
            Token::One => Expression::Constant(true),
            Token::Zero => Expression::Constant(false),
            _ => {
                return Err(self.tokenizer.error(format!(
                    "Unexpected Token {}",
                    self.tokenizer.token_string()
                )));
            }
        };
        while self.tokenizer.peek() == Token::PostNot {
            self.tokenizer.consume();
            res = Expression::not(res);
        }
        Ok(res)
    }

    fn consume(&mut self, token: Token) -> Result<(), ParseErrorAt> {
        if self.tokenizer.next() != token {
            return Err(self.tokenizer.error(format!(
                "Unexpected Token {}",
                self.tokenizer.token_string()
            )));
        }
        Ok(())
    }
}

fn is_simple_ex(tok: Token) -> bool {
    matches!(
        tok,
        Token::Not | Token::Open | Token::Ident | Token::One | Token::Zero
    )
}

/// Convenience: parse a single expression string.
pub fn parse_expression(text: &str) -> Result<Vec<Expression>, ParseError> {
    Parser::new(text).parse()
}

/// Convenience: parse an expression string and keep the error position.
pub fn parse_expression_positioned(text: &str) -> Result<Vec<Expression>, ParseErrorAt> {
    Parser::new(text).parse_positioned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positioned_errors_report_line_and_column() {
        let err = parse_expression_positioned("A & B,\nC +").unwrap_err();
        assert_eq!(err.message, "Unexpected Token EOF");
        assert_eq!(err.offset, 10);
        assert_eq!(err.line, 2);
        assert_eq!(err.column, 4);
        assert_eq!(err.length, 0);
        assert_eq!(err.snippet("A & B,\nC +"), "C +\n   ^");

        let err = parse_expression_positioned("A )").unwrap_err();
        assert_eq!(err.message, "Unexpected Token CLOSE");
        assert_eq!((err.offset, err.line, err.column, err.length), (2, 1, 3, 1));

        let err = parse_expression_positioned("(C").unwrap_err();
        assert_eq!(err.message, "Missing closed parenthesis");
        assert_eq!((err.offset, err.line, err.column), (2, 1, 3));

        let err = parse_expression_positioned("*C").unwrap_err();
        assert_eq!(err.message, "Unexpected Token AND");
        assert_eq!((err.offset, err.line, err.column, err.length), (0, 1, 1, 1));

        let err = parse_expression_positioned("let u+a+b").unwrap_err();
        assert_eq!(err.message, "Unexpected Token OR");
        assert_eq!((err.offset, err.line, err.column, err.length), (5, 1, 6, 1));
    }

    #[test]
    fn positioned_errors_handle_unicode_columns() {
        let err = parse_expression_positioned("A ∨ B,\n¬C ∧").unwrap_err();
        assert_eq!(err.message, "Unexpected Token EOF");
        assert_eq!(err.line, 2);
        assert_eq!(err.column, 5);
        assert_eq!(err.offset, 11);
    }

    #[test]
    fn plain_parse_keeps_message_only_api() {
        let err = Parser::new("A &").parse().unwrap_err();
        assert_eq!(err.message, "Unexpected Token EOF");
        let ok = Parser::new("A & B").parse().unwrap();
        assert_eq!(ok.len(), 1);
    }
}
