//! Recursive descent parser for HGS, ported from
//! `de.neemann.digital.hdl.hgs.Parser`.
//!
//! Two entry points exist: [`parse_program`] parses plain code (used by the
//! `generic` attributes of `.dig` elements) and [`parse_template`] parses
//! text templates (`<? ... ?>`, `<?= ... ?>`, `<?-` / `-?>` trimming) used by
//! HDL templates and toolchain configuration files.

use std::sync::Arc;

use crate::ast::{BinOp, Expr, FuncDef, Ref, RefPart, Stmt, UnOp};
use crate::lexer::{Lexer, Tok};
use crate::{Diagnostic, EvalError, Fix, Severity, Span};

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

/// Parses a program with error recovery and returns every syntax diagnostic.
pub(crate) fn parse_program_diagnostics(src: &str) -> Vec<Diagnostic> {
    let mut p = Parser::new_recover(src, false);
    let mut stmts = Vec::new();
    loop {
        match p.peek() {
            Ok(Tok::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                p.peeked = None;
                p.last_error_was_lex = false;
                p.lex.skip_to_next_line();
                continue;
            }
        }
        match p.parse_stmt(true) {
            Ok(s) => stmts.push(s),
            Err(_) => {
                if p.last_error_was_lex {
                    p.last_error_was_lex = false;
                    p.peeked = None;
                    p.lex.skip_to_next_line();
                } else {
                    p.recover_statement(false);
                }
            }
        }
    }
    p.diagnostics
}

/// Parses a template with error recovery and returns every syntax diagnostic.
pub(crate) fn parse_template_diagnostics(src: &str) -> Vec<Diagnostic> {
    let mut p = Parser::new_recover(src, true);
    let mut stmts = Vec::new();
    let mut text = p.lex.read_text();
    match p.next_is(&Tok::Sub) {
        Ok(true) => text = trim_right(&text),
        Ok(false) => {}
        Err(_) => {
            p.peeked = None;
            p.lex.skip_to_next_line();
        }
    }
    if !text.is_empty() {
        stmts.push(Stmt::PrintText(text));
    }
    loop {
        match p.peek() {
            Ok(Tok::Eof) => break,
            Ok(_) => {}
            Err(_) => {
                p.peeked = None;
                p.last_error_was_lex = false;
                p.lex.skip_to_next_line();
                continue;
            }
        }
        match p.parse_stmt(true) {
            Ok(s) => stmts.push(s),
            Err(_) => {
                if p.last_error_was_lex {
                    p.last_error_was_lex = false;
                    p.peeked = None;
                    p.lex.skip_to_next_line();
                } else {
                    p.recover_statement(false);
                }
            }
        }
    }
    p.diagnostics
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
    recover: bool,
    diagnostics: Vec<Diagnostic>,
    last_line: u32,
    last_error_was_lex: bool,
}

fn is_statement_start(tok: &Tok) -> bool {
    matches!(
        tok,
        Tok::Ident(_)
            | Tok::Export
            | Tok::If
            | Tok::For
            | Tok::While
            | Tok::Repeat
            | Tok::Return
            | Tok::Func
            | Tok::OpenBrace
            | Tok::Semicolon
            | Tok::ClosedBrace
            | Tok::CodeEnd
            | Tok::Sub
            | Tok::Equal
            | Tok::Eof
    )
}

fn diagnostic_code(msg: &str) -> &'static str {
    if msg.starts_with("expected:") {
        "HGS001"
    } else if msg.starts_with("unexpected Token:") {
        "HGS002"
    } else if msg.starts_with("not a number:") {
        "HGS003"
    } else if msg.starts_with("EOF detected while scanning") {
        "HGS004"
    } else if msg.starts_with("not allowed in string:") {
        "HGS005"
    } else if msg.starts_with("export ") {
        "HGS006"
    } else {
        "HGS999"
    }
}

impl Parser {
    fn new(src: &str, template: bool) -> Self {
        Parser {
            lex: Lexer::new(src),
            peeked: None,
            template,
            recover: false,
            diagnostics: Vec::new(),
            last_line: 1,
            last_error_was_lex: false,
        }
    }

    fn new_recover(src: &str, template: bool) -> Self {
        let mut p = Self::new(src, template);
        p.recover = true;
        p
    }

    fn record_diagnostic(&mut self, msg: &str, span: Span, fix: Option<Fix>) {
        if !self.recover {
            return;
        }
        if self
            .diagnostics
            .iter()
            .any(|d| d.span == span && d.message == msg)
        {
            return;
        }
        self.diagnostics.push(Diagnostic {
            severity: Severity::Error,
            code: diagnostic_code(msg).to_string(),
            message: msg.to_string(),
            span,
            notes: Vec::new(),
            fixes: fix.into_iter().collect(),
        });
    }

    fn err(&mut self, msg: impl Into<String>) -> EvalError {
        let msg = msg.into();
        self.last_error_was_lex = false;
        let (line, col, len) = self.lex.token_span();
        self.record_diagnostic(&msg, Span::new(line, col, len), None);
        EvalError(format!("{} (line {})", msg, self.lex.line()))
    }

    fn err_with_fix(&mut self, msg: impl Into<String>, fix: Fix) -> EvalError {
        let msg = msg.into();
        self.last_error_was_lex = false;
        let (line, col, len) = self.lex.token_span();
        self.record_diagnostic(&msg, Span::new(line, col, len), Some(fix));
        EvalError(format!("{} (line {})", msg, self.lex.line()))
    }

    fn lex_token(&mut self) -> Result<Tok, EvalError> {
        match self.lex.next_token() {
            Ok(t) => Ok(t),
            Err(e) => {
                self.last_error_was_lex = true;
                if self.recover {
                    let (line, col, len) = self.lex.error_span();
                    self.record_diagnostic(&e.0, Span::new(line, col, len), None);
                }
                Err(e)
            }
        }
    }

    fn peek(&mut self) -> Result<Tok, EvalError> {
        if self.peeked.is_none() {
            self.peeked = Some(self.lex_token()?);
        }
        Ok(self.peeked.clone().unwrap_or(Tok::Eof))
    }

    fn next(&mut self) -> Result<Tok, EvalError> {
        let t = if let Some(t) = self.peeked.take() {
            t
        } else {
            self.lex_token()?
        };
        self.last_line = self.lex.token_start_line();
        Ok(t)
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
            let msg = format!("expected: {}, but found: {}", t.name(), found.display());
            let literal = t.literal();
            let replacement = if literal.is_empty() {
                t.name()
            } else {
                literal
            };
            let fix = Fix {
                title: format!("Insert {replacement}"),
                replacement: replacement.to_string(),
            };
            let err = self.err_with_fix(msg, fix);
            if self.recover && is_statement_start(&found) {
                self.peeked = Some(found);
            }
            return Err(err);
        }
        Ok(())
    }

    fn expect_ident(&mut self) -> Result<String, EvalError> {
        match self.next()? {
            Tok::Ident(name) => Ok(name),
            other => {
                let msg = format!("expected: IDENT, but found: {}", other.display());
                let err = self.err(msg);
                if self.recover && is_statement_start(&other) {
                    self.peeked = Some(other);
                }
                Err(err)
            }
        }
    }

    fn unexpected(&mut self, tok: &Tok) -> EvalError {
        self.err(format!("unexpected Token: {}", tok.display()))
    }

    /// Skips tokens after a syntax error until a synchronization point.
    ///
    /// `stop_at_closed_brace` is used inside `{ ... }` blocks: recovery stops
    /// before the closing brace so the block loop can consume it. At top
    /// level a stray `}` is consumed.
    fn recover_statement(&mut self, stop_at_closed_brace: bool) {
        if let Some(tok) = &self.peeked
            && (is_statement_start(tok)
                || (stop_at_closed_brace && matches!(tok, Tok::ClosedBrace)))
        {
            return;
        }
        let mut prev_line = self.last_line;
        loop {
            let tok = match self.peek() {
                Ok(t) => t,
                Err(_) => {
                    self.peeked = None;
                    self.last_error_was_lex = false;
                    self.lex.skip_to_next_line();
                    return;
                }
            };
            let next_line = self.lex.token_start_line();
            if matches!(tok, Tok::Eof) {
                return;
            }
            if matches!(tok, Tok::ClosedBrace) {
                if stop_at_closed_brace {
                    return;
                }
                let _ = self.next();
                return;
            }
            if matches!(tok, Tok::Semicolon) {
                let _ = self.next();
                return;
            }
            if self.template && matches!(tok, Tok::CodeEnd) {
                // Leave `?>` for `parse_stmt`, which reads the following text.
                return;
            }
            if is_statement_start(&tok) && next_line > prev_line {
                return;
            }
            if matches!(tok, Tok::OpenBrace) {
                let _ = self.next();
                let mut depth = 1usize;
                while depth > 0 {
                    match self.peek() {
                        Ok(Tok::OpenBrace) => {
                            let _ = self.next();
                            depth += 1;
                        }
                        Ok(Tok::ClosedBrace) => {
                            let _ = self.next();
                            depth -= 1;
                        }
                        Ok(Tok::Eof) => return,
                        Ok(_) => {
                            let _ = self.next();
                        }
                        Err(_) => {
                            self.peeked = None;
                            self.lex.skip_to_next_line();
                            return;
                        }
                    }
                }
                return;
            }
            let _ = self.next();
            prev_line = next_line;
        }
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
                loop {
                    match self.next_is(&Tok::ClosedBrace) {
                        Ok(true) => break,
                        Ok(false) => {}
                        Err(e) => {
                            if self.recover {
                                self.peeked = None;
                                self.last_error_was_lex = false;
                                self.lex.skip_to_next_line();
                                continue;
                            }
                            return Err(e);
                        }
                    }
                    match self.peek() {
                        Ok(Tok::Eof) => break,
                        Ok(_) => {}
                        Err(e) => {
                            if self.recover {
                                self.peeked = None;
                                self.last_error_was_lex = false;
                                self.lex.skip_to_next_line();
                                continue;
                            }
                            return Err(e);
                        }
                    }
                    match self.parse_stmt(true) {
                        Ok(s) => stmts.push(s),
                        Err(e) => {
                            if self.recover {
                                if self.last_error_was_lex {
                                    self.last_error_was_lex = false;
                                    self.peeked = None;
                                    self.lex.skip_to_next_line();
                                } else {
                                    self.recover_statement(true);
                                }
                            } else {
                                return Err(e);
                            }
                        }
                    }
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
