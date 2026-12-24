//! Boolean expression parser, evaluator and simplifier.
//!
//! Port of `de.neemann.digital.analyse.parser.Parser` / `Tokenizer` and the
//! `analyse.expression` AST (`Operation`, `Not`, `Variable`, `Constant`,
//! `NamedExpression`). The simplifications and `toString()` output match the
//! Java implementation so minimised equations can be compared directly.
//!
//! In addition to the Java operators (`&`, `&&`, `*`, `∧`, `|`, `||`, `+`, `#`,
//! `∨`, `^`, `⊻`, `!`, `~`, `¬`, `'`, `=`, `!=`), `==` is accepted as an alias
//! for `=` (Java rejects `==`; this is an additive extension).

use std::collections::{BTreeSet, HashMap};
use std::fmt;

use crate::error::FsmError;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Constant(bool),
    Variable(String),
    Not(Box<Expr>),
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Xor(Vec<Expr>),
    Named(String, Box<Expr>),
}

impl Expr {
    pub fn constant(value: bool) -> Expr {
        Expr::Constant(value)
    }

    pub fn variable(name: impl Into<String>) -> Expr {
        Expr::Variable(name.into())
    }

    /// Java `Operation.and`: flattens nested ANDs and sorts operands by order string.
    pub fn and(exprs: Vec<Expr>) -> Expr {
        let mut flat = Vec::new();
        for e in exprs {
            match e {
                Expr::And(children) => flat.extend(children),
                other => flat.push(other),
            }
        }
        match flat.len() {
            0 => Expr::Constant(true),
            1 => flat.pop().unwrap(),
            _ => {
                flat.sort_by_key(|e| e.order_string());
                Expr::And(flat)
            }
        }
    }

    /// Java `Operation.or`: flattens nested ORs and sorts operands by order string.
    pub fn or(exprs: Vec<Expr>) -> Expr {
        let mut flat = Vec::new();
        for e in exprs {
            match e {
                Expr::Or(children) => flat.extend(children),
                other => flat.push(other),
            }
        }
        match flat.len() {
            0 => Expr::Constant(false),
            1 => flat.pop().unwrap(),
            _ => {
                flat.sort_by_key(|e| e.order_string());
                Expr::Or(flat)
            }
        }
    }

    /// Java `Operation.xor`.
    pub fn xor(a: Expr, b: Expr) -> Expr {
        match (&a, &b) {
            (_, Expr::Constant(true)) => Expr::not(a),
            (_, Expr::Constant(false)) => a,
            (Expr::Constant(true), _) => Expr::not(b),
            (Expr::Constant(false), _) => b,
            _ => {
                let mut v = vec![a, b];
                v.sort_by_key(|e| e.order_string());
                Expr::Xor(v)
            }
        }
    }

    /// Java `Not.not`.
    #[allow(clippy::should_implement_trait)]
    pub fn not(a: Expr) -> Expr {
        match a {
            Expr::Constant(true) => Expr::Constant(false),
            Expr::Constant(false) => Expr::Constant(true),
            Expr::Not(inner) => *inner,
            other => Expr::Not(Box::new(other)),
        }
    }

    pub fn is_constant(&self) -> bool {
        matches!(self, Expr::Constant(_))
    }

    /// Java `Expression.getOrderString`.
    pub fn order_string(&self) -> String {
        match self {
            Expr::Constant(v) => v.to_string(),
            Expr::Variable(name) => name.clone(),
            Expr::Not(inner) => inner.order_string(),
            Expr::And(children) | Expr::Or(children) | Expr::Xor(children) => children
                .first()
                .map(|e| e.order_string())
                .unwrap_or_default(),
            Expr::Named(_, inner) => inner.order_string(),
        }
    }

    /// Java `Expression.calculate` with a map context.
    pub fn calculate(&self, ctx: &HashMap<String, bool>) -> Result<bool, FsmError> {
        self.calculate_with(&|name| ctx.get(name).copied())
    }

    /// Java `Expression.calculate` with a callback context.
    pub fn calculate_with(&self, get: &dyn Fn(&str) -> Option<bool>) -> Result<bool, FsmError> {
        match self {
            Expr::Constant(v) => Ok(*v),
            Expr::Variable(name) => {
                get(name).ok_or_else(|| FsmError::Expression(format!("Variable {name} not found!")))
            }
            Expr::Not(inner) => Ok(!inner.calculate_with(get)?),
            Expr::And(children) => {
                let mut result = true;
                for c in children {
                    let v = c.calculate_with(get)?;
                    result = result && v;
                }
                Ok(result)
            }
            Expr::Or(children) => {
                let mut result = false;
                for c in children {
                    let v = c.calculate_with(get)?;
                    result = result || v;
                }
                Ok(result)
            }
            Expr::Xor(children) => {
                let mut result = false;
                for c in children {
                    let v = c.calculate_with(get)?;
                    result = (result || v) && (!result || !v);
                }
                Ok(result)
            }
            Expr::Named(_, inner) => inner.calculate_with(get),
        }
    }

    /// Java `VariableVisitor`: all variables in sorted order.
    pub fn variables(&self) -> BTreeSet<String> {
        let mut set = BTreeSet::new();
        self.collect_variables(&mut set);
        set
    }

    fn collect_variables(&self, set: &mut BTreeSet<String>) {
        match self {
            Expr::Constant(_) => {}
            Expr::Variable(name) => {
                set.insert(name.clone());
            }
            Expr::Not(inner) => inner.collect_variables(set),
            Expr::And(children) | Expr::Or(children) | Expr::Xor(children) => {
                for c in children {
                    c.collect_variables(set);
                }
            }
            Expr::Named(_, inner) => inner.collect_variables(set),
        }
    }

    /// Java `Optimizer.ComplexityVisitorL`: sum of operand counts of all operations.
    pub fn complexity(&self) -> usize {
        match self {
            Expr::Constant(_) | Expr::Variable(_) => 0,
            Expr::Not(inner) => inner.complexity(),
            Expr::And(children) | Expr::Or(children) | Expr::Xor(children) => {
                children.len() + children.iter().map(|c| c.complexity()).sum::<usize>()
            }
            Expr::Named(_, inner) => inner.complexity(),
        }
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Constant(v) => write!(f, "{v}"),
            Expr::Variable(name) => f.write_str(name),
            Expr::Not(inner) => write!(f, "not({inner})"),
            Expr::And(children) => write_op(f, "and", children),
            Expr::Or(children) => write_op(f, "or", children),
            Expr::Xor(children) => write_op(f, "xor", children),
            Expr::Named(name, inner) => write!(f, "{name}={inner}"),
        }
    }
}

fn write_op(f: &mut fmt::Formatter<'_>, name: &str, children: &[Expr]) -> fmt::Result {
    write!(f, "{name}(")?;
    for (i, c) in children.iter().enumerate() {
        if i > 0 {
            f.write_str(",")?;
        }
        write!(f, "{c}")?;
    }
    f.write_str(")")
}

// ---------------------------------------------------------------------------
// Tokenizer and parser
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Unknown(String),
    Ident(String),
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
    fn display(&self) -> String {
        match self {
            Token::Unknown(s) | Token::Ident(s) => s.clone(),
            Token::And => "AND".into(),
            Token::Or => "OR".into(),
            Token::Not => "NOT".into(),
            Token::Xor => "XOR".into(),
            Token::Open => "OPEN".into(),
            Token::Close => "CLOSE".into(),
            Token::One => "ONE".into(),
            Token::Zero => "ZERO".into(),
            Token::Eof => "EOF".into(),
            Token::Comma => "COMMA".into(),
            Token::Equal => "EQUAL".into(),
            Token::NotEqual => "NOTEQUAL".into(),
            Token::PostNot => "POSTNOT".into(),
        }
    }
}

struct Tokenizer {
    chars: Vec<char>,
    pos: usize,
    token: Option<Token>,
    ident: String,
}

impl Tokenizer {
    fn new(input: &str) -> Self {
        Tokenizer {
            chars: input.chars().collect(),
            pos: 0,
            token: None,
            ident: String::new(),
        }
    }

    fn peek_char(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn is_ident_char(c: char) -> bool {
        c.is_ascii_alphabetic() || c == '_' || c == '\\'
    }

    fn is_number_char(c: char) -> bool {
        c.is_ascii_digit()
    }

    fn read_token(&mut self) -> Token {
        while let Some(c) = self.peek_char() {
            if matches!(c, ' ' | '\n' | '\r' | '\t') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let Some(c) = self.peek_char() else {
            return Token::Eof;
        };
        self.pos += 1;
        match c {
            '0' => Token::Zero,
            '1' => Token::One,
            '(' => Token::Open,
            ')' => Token::Close,
            '⊻' | '^' => Token::Xor,
            '&' => {
                if self.peek_char() == Some('&') {
                    self.pos += 1;
                }
                Token::And
            }
            '*' | '∧' => Token::And,
            '|' => {
                if self.peek_char() == Some('|') {
                    self.pos += 1;
                }
                Token::Or
            }
            '+' | '#' | '∨' => Token::Or,
            '¬' | '~' | '!' => {
                if self.peek_char() == Some('=') {
                    self.pos += 1;
                    Token::NotEqual
                } else {
                    Token::Not
                }
            }
            ';' | ',' => Token::Comma,
            '=' => {
                // Additive extension: accept `==` as equality as well.
                if self.peek_char() == Some('=') {
                    self.pos += 1;
                }
                Token::Equal
            }
            '\'' => Token::PostNot,
            _ => {
                if Self::is_ident_char(c) {
                    let mut ident = String::new();
                    ident.push(c);
                    while let Some(n) = self.peek_char() {
                        if Self::is_ident_char(n) || Self::is_number_char(n) {
                            ident.push(n);
                            self.pos += 1;
                        } else {
                            break;
                        }
                    }
                    self.ident = ident.clone();
                    Token::Ident(ident)
                } else {
                    Token::Unknown(c.to_string())
                }
            }
        }
    }

    fn peek(&mut self) -> Token {
        if let Some(t) = &self.token {
            return t.clone();
        }
        let t = self.read_token();
        self.token = Some(t.clone());
        t
    }

    fn next(&mut self) -> Token {
        let t = self.peek();
        self.token = None;
        t
    }

    fn consume(&mut self) {
        self.token = None;
    }

    fn ident(&self) -> &str {
        &self.ident
    }
}

struct Parser {
    tok: Tokenizer,
}

impl Parser {
    fn new(input: &str) -> Self {
        Parser {
            tok: Tokenizer::new(input),
        }
    }

    fn parse(&mut self) -> Result<Vec<Expr>, FsmError> {
        let mut list = Vec::new();
        loop {
            list.push(self.parse_let()?);
            match self.tok.next() {
                Token::Eof => return Ok(list),
                Token::Comma => {}
                other => return Err(unexpected(&other)),
            }
        }
    }

    fn parse_let(&mut self) -> Result<Expr, FsmError> {
        if self.tok.peek() == Token::Ident("let".into()) && self.tok.ident() == "let" {
            self.tok.consume();
            let name = match self.tok.next() {
                Token::Ident(n) => n,
                other => return Err(unexpected(&other)),
            };
            self.expect(Token::Equal)?;
            let e = self.parse_or()?;
            Ok(Expr::Named(name, Box::new(e)))
        } else {
            self.parse_or()
        }
    }

    fn parse_or(&mut self) -> Result<Expr, FsmError> {
        let mut ex = self.parse_and()?;
        loop {
            let t = self.tok.peek();
            if t == Token::Or || t == Token::Xor {
                let t = self.tok.next();
                let rhs = self.parse_and()?;
                ex = if t == Token::Or {
                    Expr::or(vec![ex, rhs])
                } else {
                    Expr::xor(ex, rhs)
                };
            } else {
                return Ok(ex);
            }
        }
    }

    fn parse_and(&mut self) -> Result<Expr, FsmError> {
        let mut ex = self.parse_equal()?;
        loop {
            let t = self.tok.peek();
            if t == Token::And {
                self.tok.consume();
                let rhs = self.parse_equal()?;
                ex = Expr::and(vec![ex, rhs]);
            } else if is_simple_ex(&t) {
                let rhs = self.parse_equal()?;
                ex = Expr::and(vec![ex, rhs]);
            } else {
                return Ok(ex);
            }
        }
    }

    fn parse_equal(&mut self) -> Result<Expr, FsmError> {
        let mut ex = self.parse_simple_exp()?;
        loop {
            let t = self.tok.peek();
            if t == Token::Equal || t == Token::NotEqual {
                let t = self.tok.next();
                let rhs = self.parse_simple_exp()?;
                ex = Expr::xor(ex, rhs);
                if t == Token::Equal {
                    ex = Expr::not(ex);
                }
            } else {
                return Ok(ex);
            }
        }
    }

    fn parse_simple_exp(&mut self) -> Result<Expr, FsmError> {
        let mut res = match self.tok.next() {
            Token::Not => Expr::not(self.parse_simple_exp()?),
            Token::Open => {
                let e = self.parse_or()?;
                if self.tok.next() != Token::Close {
                    return Err(FsmError::Expression("Missing closed parenthesis".into()));
                }
                e
            }
            Token::Ident(name) => Expr::Variable(name),
            Token::One => Expr::Constant(true),
            Token::Zero => Expr::Constant(false),
            other => return Err(unexpected(&other)),
        };
        while self.tok.peek() == Token::PostNot {
            self.tok.consume();
            res = Expr::not(res);
        }
        Ok(res)
    }

    fn expect(&mut self, expected: Token) -> Result<(), FsmError> {
        let t = self.tok.next();
        if t != expected {
            return Err(unexpected(&t));
        }
        Ok(())
    }
}

fn is_simple_ex(t: &Token) -> bool {
    matches!(
        t,
        Token::Not | Token::Open | Token::Ident(_) | Token::One | Token::Zero
    )
}

fn unexpected(t: &Token) -> FsmError {
    FsmError::Expression(format!("Unexpected Token {}", t.display()))
}

/// Parses a comma separated list of expressions (Java `Parser.parse()`).
pub fn parse_expressions(input: &str) -> Result<Vec<Expr>, FsmError> {
    Parser::new(input).parse()
}

/// Parses exactly one expression.
pub fn parse_expression(input: &str) -> Result<Expr, FsmError> {
    let mut list = parse_expressions(input)?;
    if list.len() != 1 {
        return Err(FsmError::Expression(
            "Expected exactly one expression".into(),
        ));
    }
    Ok(list.remove(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_java_operators() {
        let cases = [
            ("A=1", "A"),
            ("A!=B", "xor(A,B)"),
            ("A & B", "and(A,B)"),
            ("A && B", "and(A,B)"),
            ("A | B", "or(A,B)"),
            ("A || B", "or(A,B)"),
            ("A + B", "or(A,B)"),
            ("A * B", "and(A,B)"),
            ("A ^ B", "xor(A,B)"),
            ("!A", "not(A)"),
            ("~A", "not(A)"),
            ("A'", "not(A)"),
            ("A B", "and(A,B)"),
            ("A=0 & B=1", "and(not(A),B)"),
            ("A = B", "not(xor(A,B))"),
            ("A # B", "or(A,B)"),
            ("A ∧ B", "and(A,B)"),
            ("A ∨ B", "or(A,B)"),
            ("¬A", "not(A)"),
            ("A ⊻ B", "xor(A,B)"),
            ("1", "true"),
            ("0", "false"),
            ("let x=A & B", "x=and(A,B)"),
            ("A==B", "not(xor(A,B))"),
        ];
        for (src, expected) in cases {
            let e = parse_expression(src).unwrap();
            assert_eq!(e.to_string(), expected, "source: {src}");
        }
    }

    #[test]
    fn parse_errors_match_java_tokens() {
        assert_eq!(
            parse_expression("A &").unwrap_err().to_string(),
            "Unexpected Token EOF"
        );
        assert_eq!(
            parse_expression("A=").unwrap_err().to_string(),
            "Unexpected Token EOF"
        );
        assert_eq!(
            parse_expression("A &&& B").unwrap_err().to_string(),
            "Unexpected Token AND"
        );
        assert_eq!(
            parse_expression("A=1,B=2").unwrap_err().to_string(),
            "Unexpected Token 2"
        );
        assert_eq!(
            parse_expression("(A & B").unwrap_err().to_string(),
            "Missing closed parenthesis"
        );
        assert_eq!(
            parse_expression("").unwrap_err().to_string(),
            "Unexpected Token EOF"
        );
    }

    #[test]
    fn evaluates_and_collects_variables() {
        let e = parse_expression("en=1 & clr=0").unwrap();
        let mut ctx = HashMap::new();
        ctx.insert("en".to_string(), true);
        ctx.insert("clr".to_string(), false);
        assert!(e.calculate(&ctx).unwrap());
        ctx.insert("clr".to_string(), true);
        assert!(!e.calculate(&ctx).unwrap());
        assert_eq!(
            e.variables().into_iter().collect::<Vec<_>>(),
            vec!["clr".to_string(), "en".to_string()]
        );
        assert_eq!(e.complexity(), 2);
    }
}
