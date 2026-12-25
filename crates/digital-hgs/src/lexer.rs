//! Tokenizer for HGS source code.
//!
//! Faithful port of `de.neemann.digital.hdl.hgs.Tokenizer`, including the
//! template text mode (`read_text`) used by HDL templates and toolchain
//! configuration files.

use crate::EvalError;

/// Lexical token. Keywords are mapped the same way the Java tokenizer maps
/// them in [`Lexer::read_ident`].
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tok {
    Ident(String),
    /// Raw number literal text (integer syntax), decoded by the parser.
    Number(String),
    /// Raw floating point literal text (contains a `.`), decoded by the parser.
    Double(String),
    Str(String),
    Open,
    Close,
    OpenBrace,
    ClosedBrace,
    OpenSquare,
    ClosedSquare,
    Dot,
    Colon,
    Semicolon,
    Comma,
    And,
    Or,
    Xor,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    ShiftLeft,
    ShiftRight,
    Equal,
    NotEqual,
    Not,
    If,
    Else,
    For,
    While,
    Func,
    Repeat,
    Until,
    Return,
    Export,
    True,
    False,
    /// `?>` or `?}` used by the template mode. Parsing it in code mode is an error.
    CodeEnd,
    /// Any character the tokenizer does not know.
    Unknown(char),
    Eof,
}

impl Tok {
    /// Token name as used by Java's `Token.name()` (and `Tokenizer.toString`).
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Tok::Ident(_) => "IDENT",
            Tok::Number(_) => "NUMBER",
            Tok::Double(_) => "DOUBLE",
            Tok::Str(_) => "STRING",
            Tok::Open => "OPEN",
            Tok::Close => "CLOSE",
            Tok::OpenBrace => "OPENBRACE",
            Tok::ClosedBrace => "CLOSEDBRACE",
            Tok::OpenSquare => "OPENSQUARE",
            Tok::ClosedSquare => "CLOSEDSQUARE",
            Tok::Dot => "DOT",
            Tok::Colon => "COLON",
            Tok::Semicolon => "SEMICOLON",
            Tok::Comma => "COMMA",
            Tok::And => "AND",
            Tok::Or => "OR",
            Tok::Xor => "XOR",
            Tok::Add => "ADD",
            Tok::Sub => "SUB",
            Tok::Mul => "MUL",
            Tok::Div => "DIV",
            Tok::Mod => "MOD",
            Tok::Less => "LESS",
            Tok::LessEqual => "LESSEQUAL",
            Tok::Greater => "GREATER",
            Tok::GreaterEqual => "GREATEREQUAL",
            Tok::ShiftLeft => "SHIFTLEFT",
            Tok::ShiftRight => "SHIFTRIGHT",
            Tok::Equal => "EQUAL",
            Tok::NotEqual => "NOTEQUAL",
            Tok::Not => "NOT",
            Tok::If => "IF",
            Tok::Else => "ELSE",
            Tok::For => "FOR",
            Tok::While => "WHILE",
            Tok::Func => "FUNC",
            Tok::Repeat => "REPEAT",
            Tok::Until => "UNTIL",
            Tok::Return => "RETURN",
            Tok::Export => "EXPORT",
            Tok::True => "TRUE",
            Tok::False => "FALSE",
            Tok::CodeEnd => "CODEEND",
            Tok::Unknown(_) => "UNKNOWN",
            Tok::Eof => "EOF",
        }
    }

    /// Textual representation as used in parser error messages: identifiers
    /// and unknown characters are shown verbatim, everything else by name.
    pub(crate) fn display(&self) -> String {
        match self {
            Tok::Ident(s) => s.clone(),
            Tok::Unknown(c) => c.to_string(),
            other => other.name().to_string(),
        }
    }

    /// Source text that would insert this token (used for quick-fix hints).
    pub(crate) fn literal(&self) -> &'static str {
        match self {
            Tok::Open => "(",
            Tok::Close => ")",
            Tok::OpenBrace => "{",
            Tok::ClosedBrace => "}",
            Tok::OpenSquare => "[",
            Tok::ClosedSquare => "]",
            Tok::Dot => ".",
            Tok::Colon => ":",
            Tok::Semicolon => ";",
            Tok::Comma => ",",
            Tok::And => "&",
            Tok::Or => "|",
            Tok::Xor => "^",
            Tok::Add => "+",
            Tok::Sub => "-",
            Tok::Mul => "*",
            Tok::Div => "/",
            Tok::Mod => "%",
            Tok::Less => "<",
            Tok::LessEqual => "<=",
            Tok::Greater => ">",
            Tok::GreaterEqual => ">=",
            Tok::ShiftLeft => "<<",
            Tok::ShiftRight => ">>",
            Tok::Equal => "=",
            Tok::NotEqual => "!=",
            Tok::Not => "~",
            Tok::Until => "until",
            Tok::Else => "else",
            Tok::CodeEnd => "?>",
            _ => "",
        }
    }
}

/// Streaming tokenizer over a source string.
pub(crate) struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: u32,
    col: u32,
    tok_start_line: u32,
    tok_start_col: u32,
    tok_end_line: u32,
    tok_end_col: u32,
    err_start_line: u32,
    err_start_col: u32,
}

impl Lexer {
    pub(crate) fn new(src: &str) -> Self {
        Lexer {
            chars: src.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
            tok_start_line: 1,
            tok_start_col: 1,
            tok_end_line: 1,
            tok_end_col: 1,
            err_start_line: 1,
            err_start_col: 1,
        }
    }

    /// Current (1-based) line number.
    pub(crate) fn line(&self) -> u32 {
        self.line
    }

    /// Start line of the most recently lexed token (1-based).
    pub(crate) fn token_start_line(&self) -> u32 {
        self.tok_start_line
    }

    /// `(line, column, length)` of the most recently lexed token. Line and
    /// column are 1-based; length is measured in Unicode scalar values and is
    /// at least 1.
    pub(crate) fn token_span(&self) -> (u32, u32, u32) {
        let len =
            if self.tok_start_line == self.tok_end_line && self.tok_end_col > self.tok_start_col {
                self.tok_end_col - self.tok_start_col
            } else {
                1
            };
        (self.tok_start_line, self.tok_start_col, len)
    }

    /// `(line, column, length)` of the token that produced the last lexical
    /// error (the start of the offending literal).
    pub(crate) fn error_span(&self) -> (u32, u32, u32) {
        let len =
            if self.err_start_line == self.tok_end_line && self.tok_end_col > self.err_start_col {
                self.tok_end_col - self.err_start_col
            } else {
                1
            };
        (self.err_start_line, self.err_start_col, len)
    }

    /// Skips the rest of the current line (used by error recovery after a
    /// lexical error such as an invalid string escape).
    pub(crate) fn skip_to_next_line(&mut self) {
        while let Some(c) = self.next_char() {
            if c == '\n' {
                break;
            }
        }
    }

    fn peek_char(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next_char(&mut self) -> Option<char> {
        let c = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn next_is(&mut self, expected: char) -> bool {
        if self.peek_char() == Some(expected) {
            self.pos += 1;
            if expected == '\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
            true
        } else {
            false
        }
    }

    /// Reads raw template text up to the next `<?` or `{?` marker. The
    /// marker itself is consumed (like Java `Tokenizer.readText`).
    pub(crate) fn read_text(&mut self) -> String {
        let mut out = String::new();
        while let Some(c) = self.next_char() {
            if c == '<' || c == '{' {
                if self.peek_char() == Some('?') {
                    self.pos += 1;
                    self.col += 1;
                    return out;
                }
                out.push(c);
            } else {
                out.push(c);
            }
        }
        out
    }

    /// Reads the next token.
    pub(crate) fn next_token(&mut self) -> Result<Tok, EvalError> {
        loop {
            let Some(c) = self.next_char() else {
                self.tok_start_line = self.line;
                self.tok_start_col = self.col;
                self.tok_end_line = self.line;
                self.tok_end_col = self.col;
                return Ok(Tok::Eof);
            };
            if matches!(c, ' ' | '\t' | '\n' | '\r') {
                continue;
            }
            self.tok_start_line = self.line;
            self.tok_start_col = self.col.saturating_sub(1).max(1);
            self.err_start_line = self.tok_start_line;
            self.err_start_col = self.tok_start_col;
            if c == '/' && self.peek_char() == Some('/') {
                // line comment: skip up to and including the newline
                self.next_is('/');
                while let Some(c) = self.next_char() {
                    if c == '\n' {
                        break;
                    }
                }
                continue;
            }
            let result = self.read_token(c);
            self.tok_end_line = self.line;
            self.tok_end_col = self.col;
            return result;
        }
    }

    fn read_token(&mut self, c: char) -> Result<Tok, EvalError> {
        match c {
            '(' => Ok(Tok::Open),
            ')' => Ok(Tok::Close),
            '{' => Ok(Tok::OpenBrace),
            '}' => Ok(Tok::ClosedBrace),
            '[' => Ok(Tok::OpenSquare),
            ']' => Ok(Tok::ClosedSquare),
            '.' => Ok(Tok::Dot),
            ':' => Ok(Tok::Colon),
            ';' => Ok(Tok::Semicolon),
            ',' => Ok(Tok::Comma),
            '&' => Ok(Tok::And),
            '|' => Ok(Tok::Or),
            '^' => Ok(Tok::Xor),
            '+' => Ok(Tok::Add),
            '-' => Ok(Tok::Sub),
            '*' => Ok(Tok::Mul),
            '%' => Ok(Tok::Mod),
            '~' => Ok(Tok::Not),
            '=' => Ok(Tok::Equal),
            '/' => Ok(Tok::Div),
            '<' => {
                if self.next_is('<') {
                    Ok(Tok::ShiftLeft)
                } else if self.next_is('=') {
                    Ok(Tok::LessEqual)
                } else {
                    Ok(Tok::Less)
                }
            }
            '>' => {
                if self.next_is('>') {
                    Ok(Tok::ShiftRight)
                } else if self.next_is('=') {
                    Ok(Tok::GreaterEqual)
                } else {
                    Ok(Tok::Greater)
                }
            }
            '!' => {
                if self.next_is('=') {
                    Ok(Tok::NotEqual)
                } else {
                    Ok(Tok::Not)
                }
            }
            '"' => self.read_string(),
            '\'' => self.read_quoted_ident(),
            '?' => {
                if self.next_is('>') || self.next_is('}') {
                    Ok(Tok::CodeEnd)
                } else {
                    Ok(Tok::Unknown('?'))
                }
            }
            c if is_ident_char(c) => Ok(self.read_ident(c)),
            c if c.is_ascii_digit() => Ok(self.read_number(c)),
            c => Ok(Tok::Unknown(c)),
        }
    }

    fn read_string(&mut self) -> Result<Tok, EvalError> {
        let mut out = String::new();
        loop {
            let Some(c) = self.next_char() else {
                return Err(EvalError(
                    "EOF detected while scanning a string".to_string(),
                ));
            };
            match c {
                '"' => return Ok(Tok::Str(out)),
                '\\' => {
                    let Some(e) = self.next_char() else {
                        return Err(EvalError(
                            "EOF detected while scanning a string".to_string(),
                        ));
                    };
                    let c = match e {
                        '\\' => '\\',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '"' => '"',
                        other => {
                            return Err(EvalError(format!("not allowed in string: \\{other}")));
                        }
                    };
                    out.push(c);
                }
                other => out.push(other),
            }
        }
    }

    fn read_quoted_ident(&mut self) -> Result<Tok, EvalError> {
        let mut out = String::new();
        loop {
            let Some(c) = self.next_char() else {
                return Err(EvalError(
                    "EOF detected while scanning escaped var name".to_string(),
                ));
            };
            if c == '\'' {
                return Ok(Tok::Ident(out));
            }
            out.push(c);
        }
    }

    fn read_number(&mut self, first: char) -> Tok {
        let mut raw = String::new();
        raw.push(first);
        let mut is_double = false;
        while let Some(c) = self.peek_char() {
            if c.is_ascii_digit() || c.is_ascii_hexdigit() || c == 'x' || c == 'X' {
                raw.push(c);
                self.pos += 1;
                self.col += 1;
            } else if c == '.' {
                raw.push(c);
                self.pos += 1;
                self.col += 1;
                is_double = true;
            } else {
                break;
            }
        }
        if is_double {
            Tok::Double(raw)
        } else {
            Tok::Number(raw)
        }
    }

    fn read_ident(&mut self, first: char) -> Tok {
        let mut raw = String::new();
        raw.push(first);
        while let Some(c) = self.peek_char() {
            if is_ident_char(c) || c.is_ascii_digit() {
                raw.push(c);
                self.pos += 1;
                self.col += 1;
            } else {
                break;
            }
        }
        match raw.as_str() {
            "if" => Tok::If,
            "else" => Tok::Else,
            "for" => Tok::For,
            "while" => Tok::While,
            "func" => Tok::Func,
            "repeat" => Tok::Repeat,
            "until" => Tok::Until,
            "return" => Tok::Return,
            "export" => Tok::Export,
            "true" => Tok::True,
            "false" => Tok::False,
            _ => Tok::Ident(raw),
        }
    }
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}
