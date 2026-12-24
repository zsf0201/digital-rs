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
}

/// Streaming tokenizer over a source string.
pub(crate) struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: u32,
}

impl Lexer {
    pub(crate) fn new(src: &str) -> Self {
        Lexer {
            chars: src.chars().collect(),
            pos: 0,
            line: 1,
        }
    }

    /// Current (1-based) line number.
    pub(crate) fn line(&self) -> u32 {
        self.line
    }

    fn peek_char(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next_char(&mut self) -> Option<char> {
        let c = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
        }
        Some(c)
    }

    fn next_is(&mut self, expected: char) -> bool {
        if self.peek_char() == Some(expected) {
            self.pos += 1;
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
                return Ok(Tok::Eof);
            };
            if matches!(c, ' ' | '\t' | '\n' | '\r') {
                continue;
            }
            match c {
                '(' => return Ok(Tok::Open),
                ')' => return Ok(Tok::Close),
                '{' => return Ok(Tok::OpenBrace),
                '}' => return Ok(Tok::ClosedBrace),
                '[' => return Ok(Tok::OpenSquare),
                ']' => return Ok(Tok::ClosedSquare),
                '.' => return Ok(Tok::Dot),
                ':' => return Ok(Tok::Colon),
                ';' => return Ok(Tok::Semicolon),
                ',' => return Ok(Tok::Comma),
                '&' => return Ok(Tok::And),
                '|' => return Ok(Tok::Or),
                '^' => return Ok(Tok::Xor),
                '+' => return Ok(Tok::Add),
                '-' => return Ok(Tok::Sub),
                '*' => return Ok(Tok::Mul),
                '%' => return Ok(Tok::Mod),
                '~' => return Ok(Tok::Not),
                '=' => return Ok(Tok::Equal),
                '/' => {
                    if self.next_is('/') {
                        // line comment: skip up to and including the newline
                        while let Some(c) = self.next_char() {
                            if c == '\n' {
                                break;
                            }
                        }
                        continue;
                    }
                    return Ok(Tok::Div);
                }
                '<' => {
                    if self.next_is('<') {
                        return Ok(Tok::ShiftLeft);
                    } else if self.next_is('=') {
                        return Ok(Tok::LessEqual);
                    }
                    return Ok(Tok::Less);
                }
                '>' => {
                    if self.next_is('>') {
                        return Ok(Tok::ShiftRight);
                    } else if self.next_is('=') {
                        return Ok(Tok::GreaterEqual);
                    }
                    return Ok(Tok::Greater);
                }
                '!' => {
                    if self.next_is('=') {
                        return Ok(Tok::NotEqual);
                    }
                    return Ok(Tok::Not);
                }
                '"' => return self.read_string(),
                '\'' => return self.read_quoted_ident(),
                '?' => {
                    if self.next_is('>') || self.next_is('}') {
                        return Ok(Tok::CodeEnd);
                    }
                    return Ok(Tok::Unknown('?'));
                }
                c if is_ident_char(c) => return Ok(self.read_ident(c)),
                c if c.is_ascii_digit() => return Ok(self.read_number(c)),
                c => return Ok(Tok::Unknown(c)),
            }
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
            } else if c == '.' {
                raw.push(c);
                self.pos += 1;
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
