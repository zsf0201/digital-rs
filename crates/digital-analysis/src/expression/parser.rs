//! Boolean expression parser (`analyse/parser`).

use super::Expression;
use crate::error::ParseError;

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
        self.is_token = true;
        self.token
    }

    fn ident(&self) -> String {
        self.builder.clone()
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

    pub fn parse(&mut self) -> Result<Vec<Expression>, ParseError> {
        let mut list = Vec::new();
        loop {
            list.push(self.parse_let()?);
            match self.tokenizer.next() {
                Token::Eof => return Ok(list),
                Token::Comma => {}
                _ => {
                    return Err(ParseError::new(format!(
                        "Unexpected Token {}",
                        self.tokenizer.token_string()
                    )));
                }
            }
        }
    }

    fn parse_let(&mut self) -> Result<Expression, ParseError> {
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

    fn parse_or(&mut self) -> Result<Expression, ParseError> {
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

    fn parse_and(&mut self) -> Result<Expression, ParseError> {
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

    fn parse_equal(&mut self) -> Result<Expression, ParseError> {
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

    fn parse_simple_exp(&mut self) -> Result<Expression, ParseError> {
        let mut res = match self.tokenizer.next() {
            Token::Not => Expression::not(self.parse_simple_exp()?),
            Token::Open => {
                let e = self.parse_or()?;
                if self.tokenizer.next() != Token::Close {
                    return Err(ParseError::new("Missing closed parenthesis"));
                }
                e
            }
            Token::Ident => Expression::Variable(self.tokenizer.ident()),
            Token::One => Expression::Constant(true),
            Token::Zero => Expression::Constant(false),
            _ => {
                return Err(ParseError::new(format!(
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

    fn consume(&mut self, token: Token) -> Result<(), ParseError> {
        if self.tokenizer.next() != token {
            return Err(ParseError::new(format!(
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
