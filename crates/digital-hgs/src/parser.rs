//! Recursive descent parser for HGS, ported from
//! `de.neemann.digital.hdl.hgs.Parser`.
//!
//! Two entry points exist: [`parse_program`] parses plain code (used by the
//! `generic` attributes of `.dig` elements) and [`parse_template`] parses
//! text templates (`<? ... ?>`, `<?= ... ?>`, `<?-` / `-?>` trimming) used by
//! HDL templates and toolchain configuration files.

use std::sync::Arc;

use crate::EvalError;
use crate::ast::{BinOp, Expr, FuncDef, Ref, RefPart, Stmt, UnOp};
use crate::lexer::{Lexer, Tok};

/// Operator precedence, lowest first (mirrors Java `OperatorPrecedence`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prec {
    Mul,
    Add,
    Shift,
    Compare,
    Equal,
    And,
    Xor,
    Or,
}

impl Prec {
    fn next_higher(self) -> Option<Prec> {
        match self {
            Prec::Mul => None,
            Prec::Add => Some(Prec::Mul),
            Prec::Shift => Some(Prec::Add),
            Prec::Compare => Some(Prec::Shift),
            Prec::Equal => Some(Prec::Compare),
            Prec::And => Some(Prec::Equal),
            Prec::Xor => Some(Prec::And),
            Prec::Or => Some(Prec::Xor),
        }
    }

    fn of_binop(op: BinOp) -> Prec {
        match op {
            BinOp::Mul | BinOp::Div | BinOp::Mod => Prec::Mul,
            BinOp::Add | BinOp::Sub => Prec::Add,
            BinOp::ShiftLeft | BinOp::ShiftRight => Prec::Shift,
            BinOp::Less | BinOp::LessEqual | BinOp::Greater | BinOp::GreaterEqual => Prec::Compare,
            BinOp::Equal | BinOp::NotEqual => Prec::Equal,
            BinOp::And => Prec::And,
            BinOp::Xor => Prec::Xor,
            BinOp::Or => Prec::Or,
        }
    }
}

fn binop_of(tok: &Tok) -> Option<BinOp> {
    Some(match tok {
        Tok::Or => BinOp::Or,
        Tok::Xor => BinOp::Xor,
        Tok::And => BinOp::And,
        Tok::Equal => BinOp::Equal,
        Tok::NotEqual => BinOp::NotEqual,
        Tok::Less => BinOp::Less,
        Tok::LessEqual => BinOp::LessEqual,
        Tok::Greater => BinOp::Greater,
        Tok::GreaterEqual => BinOp::GreaterEqual,
        Tok::ShiftLeft => BinOp::ShiftLeft,
        Tok::ShiftRight => BinOp::ShiftRight,
        Tok::Add => BinOp::Add,
        Tok::Sub => BinOp::Sub,
        Tok::Mul => BinOp::Mul,
        Tok::Div => BinOp::Div,
        Tok::Mod => BinOp::Mod,
        _ => return None,
    })
}

/// Parses a complete HGS program (one `generic` code string).
pub(crate) fn parse_program(src: &str) -> Result<Vec<Stmt>, EvalError> {
    let mut p = Parser::new(src, false);
    let mut stmts = Vec::new();
    while !matches!(p.peek()?, Tok::Eof) {
        stmts.push(p.parse_stmt(true)?);
    }
    Ok(stmts)
}

/// Parses a template source (text interleaved with `<? ... ?>` code blocks).
pub(crate) fn parse_template(src: &str) -> Result<Vec<Stmt>, EvalError> {
    let mut p = Parser::new(src, true);
    let mut stmts = Vec::new();
    let mut text = p.lex.read_text();
    if p.next_is(&Tok::Sub)? {
        text = trim_right(&text);
    }
    if !text.is_empty() {
        stmts.push(Stmt::PrintText(text));
    }
    while !matches!(p.peek()?, Tok::Eof) {
        stmts.push(p.parse_stmt(true)?);
    }
    Ok(stmts)
}

/// Java `Value.trimRight` (whitespace: space, tab, CR, LF).
pub(crate) fn trim_right(s: &str) -> String {
    s.trim_end_matches([' ', '\t', '\n', '\r']).to_string()
}

/// Java `Value.trimLeft`.
pub(crate) fn trim_left(s: &str) -> String {
    s.trim_start_matches([' ', '\t', '\n', '\r']).to_string()
}

struct Parser {
    lex: Lexer,
    peeked: Option<Tok>,
    template: bool,
}

impl Parser {
    fn new(src: &str, template: bool) -> Self {
        Parser {
            lex: Lexer::new(src),
            peeked: None,
            template,
        }
    }

    fn err(&self, msg: impl Into<String>) -> EvalError {
        EvalError(format!("{} (line {})", msg.into(), self.lex.line()))
    }

    fn peek(&mut self) -> Result<Tok, EvalError> {
        if self.peeked.is_none() {
            self.peeked = Some(self.lex.next_token()?);
        }
        Ok(self.peeked.clone().unwrap_or(Tok::Eof))
    }

    fn next(&mut self) -> Result<Tok, EvalError> {
        if let Some(t) = self.peeked.take() {
            Ok(t)
        } else {
            self.lex.next_token()
        }
    }

    fn next_is(&mut self, t: &Tok) -> Result<bool, EvalError> {
        if &self.peek()? == t {
            self.next()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn expect(&mut self, t: &Tok) -> Result<(), EvalError> {
        let found = self.next()?;
        if &found != t {
            return Err(self.err(format!(
                "expected: {}, but found: {}",
                t.name(),
                found.display()
            )));
        }
        Ok(())
    }

    fn expect_ident(&mut self) -> Result<String, EvalError> {
        match self.next()? {
            Tok::Ident(name) => Ok(name),
            other => Err(self.err(format!("expected: IDENT, but found: {}", other.display()))),
        }
    }

    fn unexpected(&self, tok: &Tok) -> EvalError {
        self.err(format!("unexpected Token: {}", tok.display()))
    }

    fn line_expr(&self, expr: Expr) -> Expr {
        Expr::Line(self.lex.line(), Box::new(expr))
    }

    fn parse_stmt(&mut self, is_real_statement: bool) -> Result<Stmt, EvalError> {
        let token = self.next()?;
        let wrap_line = !matches!(
            token,
            Tok::CodeEnd | Tok::Sub | Tok::OpenBrace | Tok::Semicolon
        );
        let stmt = self.parse_stmt_inner(token, is_real_statement)?;
        if wrap_line {
            Ok(Stmt::Line(self.lex.line(), Box::new(stmt)))
        } else {
            Ok(stmt)
        }
    }

    fn parse_stmt_inner(&mut self, token: Tok, is_real_statement: bool) -> Result<Stmt, EvalError> {
        match token {
            Tok::Export => {
                let name = match self.next()? {
                    Tok::Ident(name) => name,
                    _ => return Err(self.err("export must be followed by an identifier!")),
                };
                self.parse_ref_statement(name, true, is_real_statement)
            }
            Tok::Ident(name) => self.parse_ref_statement(name, false, is_real_statement),
            Tok::Semicolon => Ok(Stmt::Empty),
            Tok::If => {
                self.expect(&Tok::Open)?;
                let cond = self.parse_expression()?;
                let cond = self.line_expr(cond);
                self.expect(&Tok::Close)?;
                let then = Box::new(self.parse_stmt(true)?);
                let els = if self.next_is(&Tok::Else)? {
                    Some(Box::new(self.parse_stmt(true)?))
                } else {
                    None
                };
                Ok(Stmt::If { cond, then, els })
            }
            Tok::For => {
                self.expect(&Tok::Open)?;
                let init = if self.next_is(&Tok::Semicolon)? {
                    Box::new(Stmt::Empty)
                } else {
                    let s = Box::new(self.parse_stmt(false)?);
                    self.expect(&Tok::Semicolon)?;
                    s
                };
                let cond = self.parse_expression()?;
                let cond = self.line_expr(cond);
                self.expect(&Tok::Semicolon)?;
                let inc = Box::new(self.parse_stmt(false)?);
                self.expect(&Tok::Close)?;
                let body = Box::new(self.parse_stmt(true)?);
                Ok(Stmt::For {
                    init,
                    cond,
                    inc,
                    body,
                })
            }
            Tok::While => {
                self.expect(&Tok::Open)?;
                let cond = self.parse_expression()?;
                let cond = self.line_expr(cond);
                self.expect(&Tok::Close)?;
                let body = Box::new(self.parse_stmt(true)?);
                Ok(Stmt::While { cond, body })
            }
            Tok::Repeat => {
                let body = Box::new(self.parse_stmt(true)?);
                self.expect(&Tok::Until)?;
                let cond = self.parse_expression()?;
                let cond = self.line_expr(cond);
                if is_real_statement {
                    self.expect(&Tok::Semicolon)?;
                }
                Ok(Stmt::Repeat { body, cond })
            }
            Tok::OpenBrace => {
                let mut stmts = Vec::new();
                while !self.next_is(&Tok::ClosedBrace)? {
                    stmts.push(self.parse_stmt(true)?);
                }
                Ok(Stmt::Block(stmts))
            }
            Tok::Return => {
                let expr = self.parse_expression()?;
                let expr = self.line_expr(expr);
                self.expect(&Tok::Semicolon)?;
                Ok(Stmt::Return(expr))
            }
            Tok::Func => {
                let name = self.expect_ident()?;
                let func = self.parse_function()?;
                Ok(Stmt::FuncDecl { name, func })
            }
            Tok::CodeEnd if self.template => {
                let mut text = self.lex.read_text();
                if self.next_is(&Tok::Sub)? {
                    text = trim_right(&text);
                }
                Ok(Stmt::PrintText(text))
            }
            Tok::Sub if self.template => {
                self.expect(&Tok::CodeEnd)?;
                let text = trim_left(&self.lex.read_text());
                Ok(Stmt::PrintText(text))
            }
            Tok::Equal if self.template => {
                let expr = self.parse_expression()?;
                if self.peek()? != Tok::CodeEnd {
                    self.expect(&Tok::Semicolon)?;
                }
                Ok(Stmt::PrintExpr(expr))
            }
            other => Err(self.unexpected(&other)),
        }
    }

    fn parse_ref_statement(
        &mut self,
        name: String,
        export: bool,
        is_real_statement: bool,
    ) -> Result<Stmt, EvalError> {
        let r = self.parse_reference(name)?;
        let ref_token = self.next()?;
        match ref_token {
            Tok::Colon => {
                self.expect(&Tok::Equal)?;
                let expr = self.parse_expression()?;
                if is_real_statement {
                    self.expect(&Tok::Semicolon)?;
                }
                Ok(Stmt::Decl { export, r, expr })
            }
            Tok::Equal => {
                if export {
                    return Err(self.err("export is only allowed at variable declaration!"));
                }
                let expr = self.parse_expression()?;
                if is_real_statement {
                    self.expect(&Tok::Semicolon)?;
                }
                Ok(Stmt::Assign { r, expr })
            }
            Tok::Add => {
                self.expect(&Tok::Add)?;
                if export {
                    return Err(self.err("export is only allowed at variable declaration!"));
                }
                if is_real_statement {
                    self.expect(&Tok::Semicolon)?;
                }
                Ok(Stmt::Inc(r))
            }
            Tok::Sub => {
                self.expect(&Tok::Sub)?;
                if export {
                    return Err(self.err("export is only allowed at variable declaration!"));
                }
                if is_real_statement {
                    self.expect(&Tok::Semicolon)?;
                }
                Ok(Stmt::Dec(r))
            }
            Tok::Semicolon => {
                if export {
                    return Err(self.err("export is only allowed at variable declaration!"));
                }
                Ok(Stmt::ExprRef(r))
            }
            other => Err(self.unexpected(&other)),
        }
    }

    fn parse_arg_list(&mut self) -> Result<Vec<Expr>, EvalError> {
        let mut args = Vec::new();
        if !self.next_is(&Tok::Close)? {
            args.push(self.parse_expression()?);
            while self.next_is(&Tok::Comma)? {
                args.push(self.parse_expression()?);
            }
            self.expect(&Tok::Close)?;
        }
        Ok(args)
    }

    fn parse_reference(&mut self, base: String) -> Result<Ref, EvalError> {
        let mut parts = Vec::new();
        loop {
            if self.next_is(&Tok::OpenSquare)? {
                let idx = self.parse_expression()?;
                self.expect(&Tok::ClosedSquare)?;
                parts.push(RefPart::Index(idx));
            } else if self.next_is(&Tok::Open)? {
                let args = self.parse_arg_list()?;
                parts.push(RefPart::Call(args));
            } else if self.next_is(&Tok::Dot)? {
                let name = self.expect_ident()?;
                parts.push(RefPart::Field(name));
            } else {
                return Ok(Ref { base, parts });
            }
        }
    }

    fn parse_expression(&mut self) -> Result<Expr, EvalError> {
        self.parse_binary(Prec::Or)
    }

    fn parse_binary(&mut self, prec: Prec) -> Result<Expr, EvalError> {
        let mut lhs = match prec.next_higher() {
            Some(higher) => self.parse_binary(higher)?,
            None => self.parse_primary()?,
        };
        loop {
            let tok = self.peek()?;
            let Some(op) = binop_of(&tok) else {
                break;
            };
            if Prec::of_binop(op) != prec {
                break;
            }
            self.next()?;
            let rhs = match prec.next_higher() {
                Some(higher) => self.parse_binary(higher)?,
                None => self.parse_primary()?,
            };
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_primary(&mut self) -> Result<Expr, EvalError> {
        let t = self.next()?;
        match t {
            Tok::Ident(name) => Ok(Expr::Ref(self.parse_reference(name)?)),
            Tok::Number(raw) => {
                let v = decode_number(&raw).map_err(|msg| self.err(msg))?;
                Ok(Expr::Int(v))
            }
            Tok::Double(raw) => {
                let v =
                    decode_double(&raw).ok_or_else(|| self.err(format!("not a number: {raw}")))?;
                Ok(Expr::Double(v))
            }
            Tok::True => Ok(Expr::Bool(true)),
            Tok::False => Ok(Expr::Bool(false)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Sub => {
                let expr = self.parse_primary()?;
                Ok(Expr::Unary {
                    op: UnOp::Neg,
                    expr: Box::new(expr),
                })
            }
            Tok::Not => {
                let expr = self.parse_primary()?;
                Ok(Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(expr),
                })
            }
            Tok::Open => {
                let expr = self.parse_expression()?;
                self.expect(&Tok::Close)?;
                Ok(expr)
            }
            Tok::OpenBrace => self.parse_struct_literal(),
            Tok::OpenSquare => self.parse_list_literal(),
            Tok::Func => {
                let func = self.parse_function()?;
                Ok(Expr::Func(func))
            }
            other => Err(self.unexpected(&other)),
        }
    }

    fn parse_list_literal(&mut self) -> Result<Expr, EvalError> {
        let mut items = Vec::new();
        loop {
            if self.peek()? == Tok::ClosedSquare {
                self.next()?;
                return Ok(Expr::List(items));
            }
            items.push(self.parse_expression()?);
            if self.peek()? == Tok::Comma {
                self.next()?;
            }
        }
    }

    fn parse_struct_literal(&mut self) -> Result<Expr, EvalError> {
        let mut entries = Vec::new();
        loop {
            let t = self.next()?;
            match t {
                Tok::ClosedBrace => return Ok(Expr::Map(entries)),
                Tok::Ident(key) => {
                    self.expect(&Tok::Colon)?;
                    let exp = self.parse_expression()?;
                    entries.push((key, exp));
                    if !self.next_is(&Tok::Comma)? && self.peek()? != Tok::ClosedBrace {
                        let next = self.peek()?;
                        return Err(self.unexpected(&next));
                    }
                }
                other => return Err(self.unexpected(&other)),
            }
        }
    }

    fn parse_function(&mut self) -> Result<Arc<FuncDef>, EvalError> {
        self.expect(&Tok::Open)?;
        let mut params = Vec::new();
        if !self.next_is(&Tok::Close)? {
            params.push(self.expect_ident()?);
            while !self.next_is(&Tok::Close)? {
                self.expect(&Tok::Comma)?;
                params.push(self.expect_ident()?);
            }
        }
        let body = self.parse_stmt(true)?;
        Ok(Arc::new(FuncDef { params, body }))
    }
}

/// Decodes an integer literal the way Java's `Bits.decode` does: decimal,
/// `0x` hex, `0b` binary, leading-zero octal and `'c'` char literals. The
/// value is accumulated with 64 bit wrapping like Java `long` arithmetic.
fn decode_number(raw: &str) -> Result<i64, String> {
    let chars: Vec<char> = raw.chars().collect();
    if chars.is_empty() {
        return Err(format!("not a number: {raw}"));
    }
    let mut p = 0usize;
    let mut was_zero = false;
    while p < chars.len() && chars[p] == '0' {
        was_zero = true;
        p += 1;
    }
    if p >= chars.len() {
        return Ok(0);
    }
    let radix: u32;
    if was_zero {
        match chars[p] {
            'x' | 'X' => {
                radix = 16;
                p += 1;
                if p == chars.len() {
                    return Err(format!("not a number: {raw}"));
                }
            }
            'b' | 'B' => {
                radix = 2;
                p += 1;
                if p == chars.len() {
                    return Err(format!("not a number: {raw}"));
                }
            }
            _ => radix = 8,
        }
    } else if chars[p] == '\'' {
        p += 1;
        if p == chars.len() {
            return Err(format!("not a number: {raw}"));
        }
        return Ok(chars[p] as i64);
    } else {
        radix = 10;
    }
    let mut val: i64 = 0;
    while p < chars.len() {
        let Some(d) = chars[p].to_digit(radix) else {
            return Err(format!("not a number: {raw}"));
        };
        val = val
            .wrapping_mul(i64::from(radix))
            .wrapping_add(i64::from(d));
        p += 1;
    }
    Ok(val)
}

fn decode_double(raw: &str) -> Option<f64> {
    if let Ok(v) = raw.parse::<f64>() {
        return Some(v);
    }
    // Rust's float parser rejects a trailing decimal point ("1."), Java accepts it.
    format!("{raw}0").parse::<f64>().ok()
}
