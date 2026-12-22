//! Test vector language: tokenizer, parser, AST and evaluator.
//!
//! Port of `de.neemann.digital.testing.parser.*` (see `test-corpus.md` §4).
//! Error messages follow `lang_en.xml`; line numbers match the original
//! reader position semantics.

use crate::bits::{decode as bits_decode, decode_with as bits_decode_floats};
use crate::model::Model;

pub const MAX_LOOPS: i64 = 1 << 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestError {
    /// Java `ParserException` / `TestingDataException` (message printed as is).
    Parser(String),
    /// Java `RuntimeException` during emission (wrapped by TestExecutor).
    Runtime(String),
}

impl std::fmt::Display for TestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TestError::Parser(m) | TestError::Runtime(m) => f.write_str(m),
        }
    }
}

pub type PResult<T> = Result<T, TestError>;

pub fn perr<T>(msg: impl Into<String>) -> PResult<T> {
    Err(TestError::Parser(msg.into()))
}

pub fn rerr<T>(msg: impl Into<String>) -> PResult<T> {
    Err(TestError::Runtime(msg.into()))
}

// ---------------------------------------------------------------------------
// Java-compatible Random (48-bit LCG)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct JavaRandom {
    seed: u64,
}

const MULTIPLIER: u64 = 0x5DEECE66D;
const ADDEND: u64 = 0xB;
const MASK48: u64 = (1u64 << 48) - 1;

impl JavaRandom {
    pub fn from_seed(seed: i64) -> Self {
        let mut r = JavaRandom { seed: 0 };
        r.set_seed(seed);
        r
    }

    pub fn set_seed(&mut self, seed: i64) {
        self.seed = ((seed as u64) ^ MULTIPLIER) & MASK48;
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = self.seed.wrapping_mul(MULTIPLIER).wrapping_add(ADDEND) & MASK48;
        (self.seed >> (48 - bits)) as i32
    }

    pub fn next_long(&mut self) -> i64 {
        let hi = self.next(32) as i64;
        let lo = self.next(32) as i64;
        hi.wrapping_shl(32).wrapping_add(lo)
    }
}

// ---------------------------------------------------------------------------
// Tokens and tokenizer
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prec {
    Mul = 0,
    Add = 1,
    Shift = 2,
    Compare = 3,
    Equal = 4,
    And = 5,
    Xor = 6,
    Or = 7,
}

impl Prec {
    fn higher(self) -> Option<Prec> {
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    Ident(String),
    Number(String),
    BinNot,
    LogNot,
    Open,
    Close,
    Eol,
    Eof,
    Comma,
    And,
    Or,
    Xor,
    ShiftLeft,
    ShiftRight,
    Equal,
    NotEqual,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Greater,
    GreaterEqual,
    Smaller,
    SmallerEqual,
    Semicolon,
    End,
    Loop,
    Repeat,
    Bits,
    Let,
    Declare,
    Program,
    Init,
    Memory,
    While,
    ResetRandom,
    Unknown(String),
}

impl Tok {
    /// Name used in `Unexpected token ({name}) in line {line}.`
    pub fn error_name(&self) -> String {
        match self {
            Tok::Ident(s) | Tok::Unknown(s) => s.clone(),
            Tok::BinNot => "BIN_NOT".into(),
            Tok::LogNot => "LOG_NOT".into(),
            Tok::Open => "OPEN".into(),
            Tok::Close => "CLOSE".into(),
            Tok::Eol => "EOL".into(),
            Tok::Eof => "EOF".into(),
            Tok::Comma => "COMMA".into(),
            Tok::And => "AND".into(),
            Tok::Or => "OR".into(),
            Tok::Xor => "XOR".into(),
            Tok::ShiftLeft => "SHIFT_LEFT".into(),
            Tok::ShiftRight => "SHIFT_RIGHT".into(),
            Tok::Equal => "EQUAL".into(),
            Tok::NotEqual => "NOT_EQUAL".into(),
            Tok::Add => "ADD".into(),
            Tok::Sub => "SUB".into(),
            Tok::Mul => "MUL".into(),
            Tok::Div => "DIV".into(),
            Tok::Mod => "MOD".into(),
            Tok::Greater => "GREATER".into(),
            Tok::GreaterEqual => "GREATER_EQUAL".into(),
            Tok::Smaller => "SMALLER".into(),
            Tok::SmallerEqual => "SMALLER_EQUAL".into(),
            Tok::Semicolon => "SEMICOLON".into(),
            Tok::End => "END".into(),
            Tok::Loop => "LOOP".into(),
            Tok::Repeat => "REPEAT".into(),
            Tok::Bits => "BITS".into(),
            Tok::Let => "LET".into(),
            Tok::Declare => "DECLARE".into(),
            Tok::Program => "PROGRAM".into(),
            Tok::Init => "INIT".into(),
            Tok::Memory => "MEMORY".into(),
            Tok::While => "WHILE".into(),
            Tok::ResetRandom => "RESETRANDOM".into(),
            Tok::Number(_) => "NUMBER".into(),
        }
    }

    pub fn precedence(&self) -> Option<Prec> {
        match self {
            Tok::And => Some(Prec::And),
            Tok::Or => Some(Prec::Or),
            Tok::Xor => Some(Prec::Xor),
            Tok::ShiftLeft | Tok::ShiftRight => Some(Prec::Shift),
            Tok::Equal | Tok::NotEqual => Some(Prec::Equal),
            Tok::Greater | Tok::GreaterEqual | Tok::Smaller | Tok::SmallerEqual => {
                Some(Prec::Compare)
            }
            Tok::Add | Tok::Sub => Some(Prec::Add),
            Tok::Mul | Tok::Div | Tok::Mod => Some(Prec::Mul),
            _ => None,
        }
    }
}

pub struct Tokenizer {
    chars: Vec<char>,
    pos: usize,
    unread: Option<char>,
    line: i32,
    cached: Option<Tok>,
    /// Last identifier/number/unknown text (Java `builder`).
    pub text: String,
}

impl Tokenizer {
    pub fn new(src: &str) -> Self {
        Tokenizer {
            chars: src.chars().collect(),
            pos: 0,
            unread: None,
            line: 1,
            cached: None,
            text: String::new(),
        }
    }

    pub fn line(&self) -> i32 {
        self.line
    }

    fn read_int_char(&mut self) -> Option<char> {
        if let Some(c) = self.unread.take() {
            return Some(c);
        }
        if self.pos < self.chars.len() {
            let c = self.chars[self.pos];
            self.pos += 1;
            if c == '\n' {
                self.line += 1;
            }
            Some(c)
        } else {
            None
        }
    }

    fn unread_char(&mut self, c: Option<char>) {
        if let Some(c) = c {
            self.unread = Some(c);
        }
    }

    fn read_char(&mut self) -> Option<char> {
        let mut c = self.read_int_char();
        if c == Some('#') {
            loop {
                c = self.read_int_char();
                if c == Some('\n') || c.is_none() {
                    break;
                }
            }
        }
        c
    }

    pub fn peek(&mut self) -> Tok {
        if let Some(t) = &self.cached {
            return t.clone();
        }
        let t = self.scan();
        if t != Tok::Eol {
            self.cached = Some(t.clone());
        }
        t
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Tok {
        let t = self.peek();
        self.cached = None;
        t
    }

    fn scan(&mut self) -> Tok {
        let c = loop {
            match self.read_char() {
                Some(c) if c == ' ' || c == '\t' => continue,
                other => break other,
            }
        };
        let Some(c) = c else {
            return Tok::Eof;
        };
        match c {
            '\n' | '\r' => Tok::Eol, // EOL is never cached (Java quirk)
            '(' => Tok::Open,
            ')' => Tok::Close,
            ';' => Tok::Semicolon,
            '&' => Tok::And,
            '|' => Tok::Or,
            '^' => Tok::Xor,
            '+' => Tok::Add,
            '-' => Tok::Sub,
            '*' => Tok::Mul,
            '%' => Tok::Mod,
            '/' => Tok::Div,
            '<' => {
                if self.is_next_char('<') {
                    Tok::ShiftLeft
                } else if self.is_next_char('=') {
                    Tok::SmallerEqual
                } else {
                    Tok::Smaller
                }
            }
            '>' => {
                if self.is_next_char('>') {
                    Tok::ShiftRight
                } else if self.is_next_char('=') {
                    Tok::GreaterEqual
                } else {
                    Tok::Greater
                }
            }
            '~' => Tok::BinNot,
            '!' => {
                if self.is_next_char('=') {
                    Tok::NotEqual
                } else {
                    Tok::LogNot
                }
            }
            ',' => Tok::Comma,
            '=' => Tok::Equal,
            _ => {
                if is_ident_char(c) {
                    let mut b = String::new();
                    b.push(c);
                    loop {
                        let n = self.read_char();
                        match n {
                            Some(nc) if is_ident_char(nc) || nc.is_ascii_digit() => b.push(nc),
                            other => {
                                self.unread_char(other);
                                break;
                            }
                        }
                    }
                    self.text = b.clone();
                    match b.as_str() {
                        "end" => Tok::End,
                        "loop" => Tok::Loop,
                        "repeat" => Tok::Repeat,
                        "bits" => Tok::Bits,
                        "let" => Tok::Let,
                        "resetRandom" => Tok::ResetRandom,
                        "while" => Tok::While,
                        "declare" => Tok::Declare,
                        "program" => Tok::Program,
                        "init" => Tok::Init,
                        "memory" => Tok::Memory,
                        _ => Tok::Ident(b),
                    }
                } else if c.is_ascii_digit() {
                    let mut b = String::new();
                    b.push(c);
                    loop {
                        let n = self.read_char();
                        match n {
                            Some(nc)
                                if nc.is_ascii_digit()
                                    || nc.is_ascii_hexdigit()
                                    || nc == 'x'
                                    || nc == 'X'
                                    || nc == ':'
                                    || nc == '.' =>
                            {
                                b.push(nc);
                            }
                            other => {
                                self.unread_char(other);
                                break;
                            }
                        }
                    }
                    self.text = b.clone();
                    Tok::Number(b)
                } else {
                    self.text = c.to_string();
                    Tok::Unknown(c.to_string())
                }
            }
        }
    }

    fn is_next_char(&mut self, should: char) -> bool {
        let c = self.read_char();
        if c == Some(should) {
            true
        } else {
            self.unread_char(c);
            false
        }
    }

    pub fn skip_empty_lines(&mut self) {
        loop {
            let c = self.read_char();
            if c == Some('\n') || c == Some('\r') || c == Some(' ') {
                continue;
            }
            self.unread_char(c);
            break;
        }
    }

    pub fn simple_ident(&mut self) -> Tok {
        let mut b = String::new();
        loop {
            match self.read_char() {
                None => {
                    self.text = b;
                    return Tok::Eof;
                }
                Some(c @ ('\n' | '\r')) => {
                    self.text = b;
                    if !self.text.is_empty() {
                        self.unread_char(Some(c));
                        return Tok::Ident(self.text.clone());
                    } else {
                        return Tok::Eol;
                    }
                }
                Some(c) if c == '\t' || c == ' ' => {
                    if !b.is_empty() {
                        self.text = b;
                        return Tok::Ident(self.text.clone());
                    }
                }
                Some(c) => b.push(c),
            }
        }
    }
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

// ---------------------------------------------------------------------------
// AST
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Expr {
    Num(i64),
    Var(String),
    Neg(Box<Expr>),
    BinNot(Box<Expr>),
    LogNot(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Func(FuncKind, Vec<Expr>),
}

#[derive(Clone, Copy, Debug)]
pub enum BinOp {
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Eq,
    Ne,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Gt,
    Ge,
    Lt,
    Le,
}

#[derive(Clone, Copy, Debug)]
pub enum FuncKind {
    SignExt,
    Random,
    Ite,
}

#[derive(Clone, Debug)]
pub enum CellValue {
    DontCare,
    Clock,
    HighZ,
    Normal(u64),
}

impl CellValue {
    pub fn ident(text: &str) -> Result<CellValue, String> {
        let up = text.to_ascii_uppercase();
        match up.as_str() {
            "X" => Ok(CellValue::DontCare),
            "Z" => Ok(CellValue::HighZ),
            "C" => Ok(CellValue::Clock),
            _ => bits_decode(&up)
                .map(CellValue::Normal)
                .map_err(|e| e.to_string()),
        }
    }

    pub fn display(&self) -> String {
        match self {
            CellValue::DontCare => "X".into(),
            CellValue::Clock => "C".into(),
            CellValue::HighZ => "Z".into(),
            CellValue::Normal(v) => crate::bits::to_short_hex(*v),
        }
    }
}

#[derive(Clone, Debug)]
pub enum RowItem {
    Value(CellValue),
    Bits { count: i32, expr: Expr },
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub struct RowDef {
    pub line: i32,
    pub items: Vec<RowItem>,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Row(RowDef),
    Let {
        name: String,
        expr: Expr,
    },
    ResetRandom,
    Repeat {
        var: String,
        count: i64,
        inner: Vec<Stmt>,
    },
    While {
        cond: Expr,
        inner: Vec<Stmt>,
    },
}

#[derive(Clone, Debug)]
pub struct VirtualSignalDef {
    pub name: String,
    pub expr: Expr,
}

#[derive(Clone, Debug)]
pub enum InitAction {
    Signal { name: String, value: i64 },
    Memory { name: String, addr: i64, value: i64 },
    Program(Vec<i64>),
}

#[derive(Clone, Debug)]
pub struct ParsedTest {
    pub names: Vec<String>,
    pub stmts: Vec<Stmt>,
    pub virtual_signals: Vec<VirtualSignalDef>,
    pub initializer: Vec<InitAction>,
}

// ---------------------------------------------------------------------------
// Runtime evaluation context
// ---------------------------------------------------------------------------

pub struct Runtime {
    /// Stack of variable scopes; index 0 is the top-level scope.
    pub scopes: Vec<Vec<(String, i64)>>,
    pub rng: JavaRandom,
    pub seed: i64,
}

impl Runtime {
    pub fn new(seed: i64) -> Self {
        Runtime {
            scopes: vec![Vec::new()],
            rng: JavaRandom::from_seed(seed),
            seed,
        }
    }

    pub fn set_var(&mut self, name: &str, value: i64) {
        if let Some(scope) = self.scopes.last_mut() {
            if let Some(e) = scope.iter_mut().find(|(k, _)| k == name) {
                e.1 = value;
            } else {
                scope.push((name.to_string(), value));
            }
        }
    }

    pub fn push_scope(&mut self) {
        self.scopes.push(Vec::new());
    }

    pub fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
    }

    fn get_local_or_model(&self, name: &str, model: Option<&Model>) -> Option<i64> {
        for scope in self.scopes.iter().rev() {
            for (k, v) in scope {
                if k == name {
                    return Some(*v);
                }
            }
        }
        if let Some(m) = model {
            for t in &m.test_outputs {
                if t.name == name {
                    return Some(m.signals[t.id].get_value() as i64);
                }
            }
        }
        None
    }

    /// Java `Context.toString()` (used in row descriptions).
    pub fn context_string(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for scope in &self.scopes {
            for (k, v) in scope {
                parts.push(format!("{k}={v}"));
            }
        }
        parts.join(";")
    }

    pub fn reset_random(&mut self) {
        self.rng.set_seed(self.seed);
    }
}

fn runtime_err_from_div() -> TestError {
    TestError::Runtime("/ by zero".into())
}

impl Expr {
    pub fn eval(&self, rt: &mut Runtime, model: Option<&Model>) -> PResult<i64> {
        match self {
            Expr::Num(v) => Ok(*v),
            Expr::Var(name) => match rt.get_local_or_model(name, model) {
                Some(v) => Ok(v),
                None => perr(format!("Variable {name} not found!")),
            },
            Expr::Neg(e) => Ok(e.eval(rt, model)?.wrapping_neg()),
            Expr::BinNot(e) => Ok(!e.eval(rt, model)?),
            Expr::LogNot(e) => Ok(if e.eval(rt, model)? == 0 { 1 } else { 0 }),
            Expr::Bin(op, a, b) => {
                let x = a.eval(rt, model)?;
                let y = b.eval(rt, model)?;
                Ok(match op {
                    BinOp::And => x & y,
                    BinOp::Or => x | y,
                    BinOp::Xor => x ^ y,
                    BinOp::Shl => x.wrapping_shl(y as u32),
                    BinOp::Shr => x.wrapping_shr(y as u32),
                    BinOp::Eq => {
                        if x == y {
                            1
                        } else {
                            0
                        }
                    }
                    BinOp::Ne => {
                        if x != y {
                            1
                        } else {
                            0
                        }
                    }
                    BinOp::Add => x.wrapping_add(y),
                    BinOp::Sub => x.wrapping_sub(y),
                    BinOp::Mul => x.wrapping_mul(y),
                    BinOp::Div => {
                        if y == 0 {
                            return Err(runtime_err_from_div());
                        }
                        x.wrapping_div(y)
                    }
                    BinOp::Mod => {
                        if y == 0 {
                            return Err(runtime_err_from_div());
                        }
                        x.wrapping_rem(y)
                    }
                    BinOp::Gt => {
                        if x > y {
                            1
                        } else {
                            0
                        }
                    }
                    BinOp::Ge => {
                        if x >= y {
                            1
                        } else {
                            0
                        }
                    }
                    BinOp::Lt => {
                        if x < y {
                            1
                        } else {
                            0
                        }
                    }
                    BinOp::Le => {
                        if x <= y {
                            1
                        } else {
                            0
                        }
                    }
                })
            }
            Expr::Func(kind, args) => match kind {
                FuncKind::SignExt => {
                    let bits = args[0].eval(rt, model)? as i32;
                    if !(0..=63).contains(&bits) {
                        return perr(format!("Invalid value {bits} in function signExt!"));
                    }
                    let value = args[1].eval(rt, model)?;
                    let mask = 1i64.wrapping_shl(bits as u32).wrapping_sub(1);
                    let sign_bit = 1i64.wrapping_shl((bits - 1) as u32);
                    if (value & sign_bit) != 0 {
                        Ok((value & mask) | !mask)
                    } else {
                        Ok(value & mask)
                    }
                }
                FuncKind::Random => {
                    let v = rt.rng.next_long();
                    let max = args[0].eval(rt, model)?;
                    if max == 0 {
                        return Err(runtime_err_from_div());
                    }
                    let r = (v as u64) % (max as u64);
                    Ok(r as i64)
                }
                FuncKind::Ite => {
                    let cond = args[0].eval(rt, model)?;
                    if cond != 0 {
                        args[1].eval(rt, model)
                    } else {
                        args[2].eval(rt, model)
                    }
                }
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

pub struct Parser {
    tok: Tokenizer,
    names: Vec<String>,
    virtual_signals: Vec<VirtualSignalDef>,
    initializer: Vec<InitAction>,
    /// Parse-time random (Java `new Random()`), used for loop counts.
    parse_rt: Runtime,
}

impl Parser {
    pub fn new(data: &str) -> Self {
        Parser {
            tok: Tokenizer::new(data),
            names: Vec::new(),
            virtual_signals: Vec::new(),
            initializer: Vec::new(),
            parse_rt: Runtime::new(0),
        }
    }

    pub fn parse(mut self) -> PResult<ParsedTest> {
        self.parse_header()?;
        let stmts = self.parse_rows(None)?;
        self.expect(Tok::Eof)?;
        Ok(ParsedTest {
            names: self.names,
            stmts,
            virtual_signals: self.virtual_signals,
            initializer: self.initializer,
        })
    }

    fn unexpected<T>(&self, t: &Tok) -> PResult<T> {
        perr(format!(
            "Unexpected token ({}) in line {}.",
            t.error_name(),
            self.tok.line()
        ))
    }

    fn parse_header(&mut self) -> PResult<()> {
        self.tok.skip_empty_lines();
        loop {
            match self.tok.simple_ident() {
                Tok::Ident(name) => {
                    if self.names.contains(&name) {
                        return perr(format!("Signal {name} is used twice!"));
                    }
                    self.names.push(name);
                }
                Tok::Eol => return Ok(()),
                other => return self.unexpected(&other),
            }
        }
    }

    fn expect(&mut self, expected: Tok) -> PResult<()> {
        let t = self.tok.next();
        if std::mem::discriminant(&t) != std::mem::discriminant(&expected) {
            return self.unexpected(&t);
        }
        Ok(())
    }

    fn parse_int(&mut self) -> PResult<i64> {
        let e = self.parse_expr()?;
        e.eval(&mut self.parse_rt, None)
    }

    fn parse_rows(&mut self, end: Option<Tok>) -> PResult<Vec<Stmt>> {
        let mut list = Vec::new();
        loop {
            let t = self.tok.peek();
            match t {
                Tok::Eol => continue, // peek consumed the newline, not cached
                Tok::Eof => {
                    if end.is_some() {
                        return self.unexpected(&t);
                    }
                    return Ok(list);
                }
                Tok::Bits | Tok::Open | Tok::Ident(_) | Tok::Number(_) => {
                    let row = self.parse_single_row()?;
                    list.push(Stmt::Row(row));
                }
                Tok::Init => {
                    self.tok.next();
                    self.expect(Tok::Ident(String::new()))?;
                    let name = self.last_ident();
                    self.expect(Tok::Equal)?;
                    let mut sign = 1i64;
                    if self.tok.peek() == Tok::Sub {
                        self.tok.next();
                        sign = -1;
                    }
                    self.expect_number()?;
                    let n = self.last_number()?;
                    self.expect(Tok::Semicolon)?;
                    self.initializer.push(InitAction::Signal {
                        name,
                        value: sign.wrapping_mul(n),
                    });
                }
                Tok::Memory => {
                    self.tok.next();
                    self.expect(Tok::Ident(String::new()))?;
                    let name = self.last_ident();
                    self.expect(Tok::Open)?;
                    self.expect_number()?;
                    let addr = self.last_number()?;
                    self.expect(Tok::Close)?;
                    self.expect(Tok::Equal)?;
                    self.expect_number()?;
                    let value = self.last_number()?;
                    self.expect(Tok::Semicolon)?;
                    self.initializer
                        .push(InitAction::Memory { name, addr, value });
                }
                Tok::Program => {
                    self.tok.next();
                    let words = self.parse_data()?;
                    self.initializer.push(InitAction::Program(words));
                }
                Tok::Declare => {
                    self.tok.next();
                    self.expect(Tok::Ident(String::new()))?;
                    let sig_name = self.last_ident();
                    self.expect(Tok::Equal)?;
                    let expr = self.parse_expr()?;
                    self.expect(Tok::Semicolon)?;
                    if self.virtual_signals.iter().any(|v| v.name == sig_name) {
                        return perr(format!(
                            "Virtual signal {sig_name} declared twice in line {}!",
                            self.tok.line()
                        ));
                    }
                    self.virtual_signals.push(VirtualSignalDef {
                        name: sig_name,
                        expr,
                    });
                }
                Tok::End => {
                    self.tok.next();
                    match end {
                        Some(Tok::Loop) => {
                            self.expect(Tok::Loop)?;
                            return Ok(list);
                        }
                        Some(Tok::While) => {
                            self.expect(Tok::While)?;
                            return Ok(list);
                        }
                        _ => return self.unexpected(&t),
                    }
                }
                Tok::Let => {
                    self.tok.next();
                    self.expect(Tok::Ident(String::new()))?;
                    let name = self.last_ident();
                    self.expect(Tok::Equal)?;
                    let expr = self.parse_expr()?;
                    self.expect(Tok::Semicolon)?;
                    list.push(Stmt::Let { name, expr });
                }
                Tok::ResetRandom => {
                    self.tok.next();
                    self.expect(Tok::Semicolon)?;
                    list.push(Stmt::ResetRandom);
                }
                Tok::Repeat => {
                    self.tok.next();
                    self.expect(Tok::Open)?;
                    let count = self.parse_int()?;
                    self.expect(Tok::Close)?;
                    let row = self.parse_single_row()?;
                    if count > MAX_LOOPS {
                        return perr("Too many iterations in a loop.");
                    }
                    list.push(Stmt::Repeat {
                        var: "n".into(),
                        count,
                        inner: vec![Stmt::Row(row)],
                    });
                }
                Tok::Loop => {
                    self.tok.next();
                    self.expect(Tok::Open)?;
                    self.expect(Tok::Ident(String::new()))?;
                    let var = self.last_ident();
                    self.expect(Tok::Comma)?;
                    let count = self.parse_int()?;
                    self.expect(Tok::Close)?;
                    let inner = self.parse_rows(Some(Tok::Loop))?;
                    if count > MAX_LOOPS {
                        return perr("Too many iterations in a loop.");
                    }
                    list.push(Stmt::Repeat { var, count, inner });
                }
                Tok::While => {
                    self.tok.next();
                    self.expect(Tok::Open)?;
                    let cond = self.parse_expr()?;
                    self.expect(Tok::Close)?;
                    let inner = self.parse_rows(Some(Tok::While))?;
                    list.push(Stmt::While { cond, inner });
                }
                other => return self.unexpected(&other),
            }
        }
    }

    fn last_ident(&self) -> String {
        self.tok.text.clone()
    }

    fn expect_number(&mut self) -> PResult<String> {
        let t = self.tok.next();
        match t {
            Tok::Number(s) => Ok(s),
            other => self.unexpected(&other),
        }
    }

    fn last_number(&mut self) -> PResult<i64> {
        let text = self.tok.text.clone();
        self.conv_to_long(&text)
    }

    fn conv_to_long(&self, text: &str) -> PResult<i64> {
        match bits_decode_floats(text, true) {
            Ok(v) => Ok(v as i64),
            Err(_) => perr(format!(
                "Value {} in line {} is not a number!",
                text,
                self.tok.line()
            )),
        }
    }

    fn parse_data(&mut self) -> PResult<Vec<i64>> {
        self.expect(Tok::Open)?;
        let mut data = Vec::new();
        loop {
            let text = self.expect_number()?;
            let v = match bits_decode_floats(&text, true) {
                Ok(v) => v as i64,
                Err(_) => {
                    return perr(format!(
                        "Value {} in line {} is not a number!",
                        text,
                        self.tok.line()
                    ));
                }
            };
            data.push(v);
            match self.tok.next() {
                Tok::Comma => continue,
                Tok::Close => return Ok(data),
                other => return self.unexpected(&other),
            }
        }
    }

    fn parse_single_row(&mut self) -> PResult<RowDef> {
        let mut row: Option<RowDef> = None;
        loop {
            let token = self.tok.next();
            if row.is_none() {
                row = Some(RowDef {
                    line: self.tok.line(),
                    items: Vec::new(),
                });
            }
            let r = row.as_mut().unwrap();
            match token {
                Tok::Number(text) => {
                    let v = bits_decode_floats(&text, true).map_err(|_| {
                        TestError::Parser(format!(
                            "Value {} in line {} is not a number!",
                            text,
                            self.tok.line()
                        ))
                    })? as i64;
                    r.items.push(RowItem::Value(CellValue::Normal(v as u64)));
                }
                Tok::Bits => {
                    self.expect(Tok::Open)?;
                    let bit_count = self.parse_int()? as i32;
                    self.expect(Tok::Comma)?;
                    let expr = self.parse_expr()?;
                    r.items.push(RowItem::Bits {
                        count: bit_count,
                        expr,
                    });
                    self.expect(Tok::Close)?;
                }
                Tok::Ident(text) => match CellValue::ident(&text) {
                    Ok(v) => r.items.push(RowItem::Value(v)),
                    Err(_) => {
                        return perr(format!(
                            "Value {} in line {} is not a number!",
                            text,
                            self.tok.line()
                        ));
                    }
                },
                Tok::Open => {
                    let expr = self.parse_expr()?;
                    r.items.push(RowItem::Expr(expr));
                    self.expect(Tok::Close)?;
                }
                Tok::Eof | Tok::Eol => return Ok(row.unwrap()),
                other => return self.unexpected(&other),
            }
        }
    }

    fn parse_expr(&mut self) -> PResult<Expr> {
        self.parse_expr_prec(Prec::Or)
    }

    fn parse_expr_prec(&mut self, op: Prec) -> PResult<Expr> {
        let mut ac = self.next_operand(op)?;
        while let Some(p) = self.tok.peek().precedence() {
            if p != op {
                break;
            }
            let tok = self.tok.next();
            let bin = match tok {
                Tok::And => BinOp::And,
                Tok::Or => BinOp::Or,
                Tok::Xor => BinOp::Xor,
                Tok::ShiftLeft => BinOp::Shl,
                Tok::ShiftRight => BinOp::Shr,
                Tok::Equal => BinOp::Eq,
                Tok::NotEqual => BinOp::Ne,
                Tok::Add => BinOp::Add,
                Tok::Sub => BinOp::Sub,
                Tok::Mul => BinOp::Mul,
                Tok::Div => BinOp::Div,
                Tok::Mod => BinOp::Mod,
                Tok::Greater => BinOp::Gt,
                Tok::GreaterEqual => BinOp::Ge,
                Tok::Smaller => BinOp::Lt,
                Tok::SmallerEqual => BinOp::Le,
                _ => unreachable!(),
            };
            let b = self.next_operand(op)?;
            ac = Expr::Bin(bin, Box::new(ac), Box::new(b));
        }
        Ok(ac)
    }

    fn next_operand(&mut self, op: Prec) -> PResult<Expr> {
        match op.higher() {
            Some(pr) => self.parse_expr_prec(pr),
            None => self.parse_ident(),
        }
    }

    fn parse_ident(&mut self) -> PResult<Expr> {
        let t = self.tok.next();
        match t {
            Tok::Ident(name) => {
                if self.tok.peek() == Tok::Open {
                    let mut args = Vec::new();
                    loop {
                        // consume OPEN or COMMA
                        self.tok.next();
                        args.push(self.parse_expr()?);
                        if self.tok.peek() == Tok::Comma {
                            continue;
                        }
                        break;
                    }
                    self.expect(Tok::Close)?;
                    self.find_function(&name, args)
                } else {
                    Ok(Expr::Var(name))
                }
            }
            Tok::Number(text) => {
                let v = bits_decode_floats(&text, true).map_err(|_| {
                    TestError::Parser(format!(
                        "Value {} in line {} is not a number!",
                        text,
                        self.tok.line()
                    ))
                })? as i64;
                Ok(Expr::Num(v))
            }
            Tok::Sub => {
                let e = self.parse_ident()?;
                Ok(Expr::Neg(Box::new(e)))
            }
            Tok::BinNot => {
                let e = self.parse_ident()?;
                Ok(Expr::BinNot(Box::new(e)))
            }
            Tok::LogNot => {
                let e = self.parse_ident()?;
                Ok(Expr::LogNot(Box::new(e)))
            }
            Tok::Open => {
                let e = self.parse_expr()?;
                self.expect(Tok::Close)?;
                Ok(e)
            }
            other => self.unexpected(&other),
        }
    }

    fn find_function(&self, name: &str, args: Vec<Expr>) -> PResult<Expr> {
        let (kind, expected) = match name {
            "signExt" => (FuncKind::SignExt, 2),
            "random" => (FuncKind::Random, 1),
            "ite" => (FuncKind::Ite, 3),
            _ => {
                return perr(format!(
                    "Function {name} not found in line {}!",
                    self.tok.line()
                ));
            }
        };
        if args.len() != expected {
            return perr(format!(
                "Number of arguments in function {name} in line {} not correct (found {}, expected {})!",
                self.tok.line(),
                args.len(),
                expected
            ));
        }
        Ok(Expr::Func(kind, args))
    }
}

/// Parses test vector text into the reusable description.
pub fn parse_test(data: &str) -> PResult<ParsedTest> {
    Parser::new(data).parse()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_and_expression_priority() {
        let p = parse_test("A B Y\n0 0 0\n1 1 1\n").unwrap();
        assert_eq!(p.names, vec!["A", "B", "Y"]);
        assert_eq!(p.stmts.len(), 2);
        // precedence: * before + before shift before compare before & before |
        let e = Expr::Bin(
            BinOp::Add,
            Box::new(Expr::Num(1)),
            Box::new(Expr::Bin(
                BinOp::Mul,
                Box::new(Expr::Num(2)),
                Box::new(Expr::Num(3)),
            )),
        );
        let mut rt = Runtime::new(0);
        assert_eq!(e.eval(&mut rt, None).unwrap(), 7);
        // unary chains: -a*b == (-a)*b
        let e2 = Expr::Bin(
            BinOp::Mul,
            Box::new(Expr::Neg(Box::new(Expr::Var("a".into())))),
            Box::new(Expr::Var("b".into())),
        );
        rt.set_var("a", 3);
        rt.set_var("b", 2);
        assert_eq!(e2.eval(&mut rt, None).unwrap(), -6);
    }

    #[test]
    fn header_duplicate_is_rejected() {
        let e = parse_test("A A\n0 0\n").unwrap_err();
        assert_eq!(e.to_string(), "Signal A is used twice!");
    }

    #[test]
    fn repeat_loop_bits_like_help_text() {
        let data = "A B S\nrepeat(4) bits(2,n) (n>>1) (n&1)\n";
        let p = parse_test(data).unwrap();
        assert_eq!(p.stmts.len(), 1);
    }

    #[test]
    fn too_many_iterations() {
        let data = "A\nrepeat(16777217) 0\n";
        let e = parse_test(data).unwrap_err();
        assert_eq!(e.to_string(), "Too many iterations in a loop.");
    }

    #[test]
    fn syntax_error_has_java_line() {
        let data = "A B\n0 1\n0 @\n";
        let e = parse_test(data).unwrap_err();
        assert!(e.to_string().starts_with("Unexpected token ("), "{}", e);
    }

    #[test]
    fn java_random_matches_known_sequence() {
        // java.util.Random(42).nextLong() == -5025562857975149833L
        let mut r = JavaRandom::from_seed(42);
        assert_eq!(r.next_long(), -5025562857975149833i64);
    }
}
