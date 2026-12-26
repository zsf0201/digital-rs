//! External HDL components and external tool integration
//! (port of `core.extern.*`).

use crate::HdlError;
use digital_components::pins::{ElemPin, external_ports, generic_pins};
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::model::{CoreError, Pull};
use digital_formats::DigElement;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

// ---------------------------------------------------------------------------
// External element pins
// ---------------------------------------------------------------------------

fn transform(p: (i64, i64), origin: (i64, i64), rotation: i64, mirror: bool) -> (i64, i64) {
    let (x, y) = if mirror { (p.0, -p.1) } else { p };
    let (rx, ry) = match rotation.rem_euclid(4) {
        0 => (x, y),
        1 => (y, -x),
        2 => (-x, -y),
        _ => (-y, x),
    };
    (origin.0 + rx, origin.1 + ry)
}

/// Pins of `External` / `ExternalFile` elements (Java `ExternCreator`).
pub fn external_pins(el: &DigElement) -> Result<Vec<ElemPin>, CoreError> {
    let a = &el.attributes;
    let ins: Vec<String> = external_ports(a, "externalInputs", "in")
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    let outs: Vec<String> = external_ports(a, "externalOutputs", "out")
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    let width = a.int_or("Width", 3);
    let raw = generic_pins(&ins, &outs, false, false, &[], true, width);
    let rotation = a.rotation();
    let mirror = a.mirror();
    Ok(raw
        .into_iter()
        .map(|(name, dir, pos)| ElemPin {
            name,
            dir,
            pos: transform(pos, el.pos, rotation, mirror),
            pull: Pull::None,
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Port definitions
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub name: String,
    pub bits: u32,
}

impl Port {
    pub fn new(name: impl Into<String>, bits: u32) -> Self {
        Port {
            name: name.into(),
            bits,
        }
    }

    pub fn parse(s: &str) -> Self {
        let s = s.trim();
        match s.find(':') {
            None => Port {
                name: s.to_string(),
                bits: 1,
            },
            Some(p) => {
                let name = s[..p].to_string();
                let bits = digital_core::bits::decode(&s[p + 1..])
                    .map(|v| v.clamp(0, 64) as u32)
                    .unwrap_or(1);
                Port { name, bits }
            }
        }
    }
}

impl std::fmt::Display for Port {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.bits == 1 {
            write!(f, "{}", self.name)
        } else {
            write!(f, "{}:{}", self.name, self.bits)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PortDefinition {
    pub ports: Vec<Port>,
}

impl PortDefinition {
    pub fn parse(def: &str) -> Self {
        let mut ports = Vec::new();
        for tok in def.split(',') {
            let t = tok.trim();
            if t.is_empty() {
                continue;
            }
            ports.push(Port::parse(t));
        }
        PortDefinition { ports }
    }

    pub fn add_port(&mut self, name: impl Into<String>, bits: u32) {
        self.ports.push(Port::new(name, bits));
    }

    pub fn size(&self) -> usize {
        self.ports.len()
    }

    pub fn bits(&self) -> u32 {
        self.ports.iter().map(|p| p.bits).sum()
    }

    pub fn get(&self, i: usize) -> Option<&Port> {
        self.ports.get(i)
    }

    pub fn to_def_string(&self) -> String {
        self.ports
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }

    pub fn as_pairs(&self) -> Vec<(String, u32)> {
        self.ports
            .iter()
            .map(|p| (p.name.clone(), p.bits))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Options
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Options {
    list: Vec<String>,
}

impl Options {
    pub fn new() -> Self {
        Options { list: Vec::new() }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn add(mut self, option: impl Into<String>) -> Self {
        self.list.push(option.into());
        self
    }

    pub fn add_string(mut self, options: &str) -> Self {
        let mut opt = String::new();
        let mut in_quote = false;
        let mut quote_count = 0;
        let chars: Vec<char> = options.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '"' {
                in_quote = !in_quote;
                quote_count += 1;
            }
            if c == '\\' && i + 1 < chars.len() && !in_quote {
                i += 1;
                opt.push(match chars[i] {
                    't' => '\t',
                    'n' => '\n',
                    'r' => '\r',
                    other => other,
                });
            } else if c.is_whitespace() && !in_quote {
                if !opt.is_empty() {
                    self.push_quote(&opt, quote_count);
                    quote_count = 0;
                }
                opt.clear();
            } else {
                opt.push(c);
            }
            i += 1;
        }
        if !opt.is_empty() {
            self.push_quote(&opt, quote_count);
        }
        self
    }

    fn push_quote(&mut self, opt: &str, quote_count: usize) {
        if quote_count == 2 && opt.starts_with('"') && opt.ends_with('"') && opt.len() >= 2 {
            self.list.push(opt[1..opt.len() - 1].to_string());
        } else {
            self.list.push(opt.to_string());
        }
    }

    pub fn list(&self) -> &[String] {
        &self.list
    }

    pub fn into_vec(self) -> Vec<String> {
        self.list
    }
}

// ---------------------------------------------------------------------------
// VHDL tokenizer
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VhdlToken {
    Unknown,
    Ident,
    Open,
    Close,
    Number,
    Comma,
    Colon,
    Semicolon,
}

pub struct VhdlTokenizer {
    chars: Vec<char>,
    pos: usize,
    token: VhdlToken,
    value: String,
    is_token: bool,
    unread: Option<char>,
}

impl VhdlTokenizer {
    pub fn new(src: &str) -> Self {
        VhdlTokenizer {
            chars: src.chars().collect(),
            pos: 0,
            token: VhdlToken::Unknown,
            value: String::new(),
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

    fn is_ident(c: char) -> bool {
        c.is_ascii_alphabetic() || c == '_'
    }

    fn is_number(c: char) -> bool {
        c.is_ascii_digit()
    }

    fn is_ws(c: char) -> bool {
        matches!(c, ' ' | '\n' | '\r' | '\t')
    }

    pub fn peek(&mut self) -> Result<VhdlToken, HdlError> {
        if self.is_token {
            return Ok(self.token);
        }
        let mut c;
        loop {
            c = self.read_char();
            if c == Some('-') {
                let cc = self.read_char();
                if cc == Some('-') {
                    loop {
                        c = self.read_char();
                        if c.is_none() || c == Some('\n') {
                            break;
                        }
                    }
                } else {
                    self.unread_char(cc);
                }
            }
            if let Some(ch) = c {
                if !Self::is_ws(ch) {
                    break;
                }
            } else {
                break;
            }
        }
        let Some(c) = c else {
            return Err(HdlError::new("unexpected EOF"));
        };
        self.value.clear();
        match c {
            '(' => self.token = VhdlToken::Open,
            ')' => self.token = VhdlToken::Close,
            ';' => self.token = VhdlToken::Semicolon,
            ',' => self.token = VhdlToken::Comma,
            ':' => self.token = VhdlToken::Colon,
            _ => {
                if Self::is_ident(c) {
                    self.token = VhdlToken::Ident;
                    self.value.push(c);
                    loop {
                        let n = self.read_char();
                        match n {
                            Some(ch) if Self::is_ident(ch) || Self::is_number(ch) => {
                                self.value.push(ch)
                            }
                            other => {
                                self.unread_char(other);
                                break;
                            }
                        }
                    }
                } else if Self::is_number(c) {
                    self.token = VhdlToken::Number;
                    self.value.push(c);
                    loop {
                        let n = self.read_char();
                        match n {
                            Some(ch) if Self::is_number(ch) => self.value.push(ch),
                            other => {
                                self.unread_char(other);
                                break;
                            }
                        }
                    }
                } else {
                    self.token = VhdlToken::Unknown;
                    self.value.push(c);
                }
            }
        }
        self.is_token = true;
        Ok(self.token)
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<VhdlToken, HdlError> {
        let t = self.peek()?;
        self.is_token = false;
        Ok(t)
    }

    pub fn consume(&mut self, t: VhdlToken) -> Result<(), HdlError> {
        if self.next()? != t {
            return Err(HdlError::new("ident expected"));
        }
        Ok(())
    }

    pub fn consume_ident(&mut self) -> Result<String, HdlError> {
        if self.next()? != VhdlToken::Ident {
            return Err(HdlError::new("ident expected"));
        }
        Ok(self.value.clone())
    }

    pub fn consume_ident_is(&mut self, ident: &str) -> Result<(), HdlError> {
        if self.next()? != VhdlToken::Ident {
            return Err(HdlError::new("ident expected"));
        }
        if self.value.eq_ignore_ascii_case(ident) {
            Ok(())
        } else {
            Err(HdlError::new(format!("ident {ident} expected")))
        }
    }

    pub fn consume_number(&mut self) -> Result<i32, HdlError> {
        if self.next()? != VhdlToken::Number {
            return Err(HdlError::new("ident expected"));
        }
        self.value
            .parse::<i32>()
            .map_err(|_| HdlError::new(format!("not a number {}", self.value)))
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

// ---------------------------------------------------------------------------
// Verilog tokenizer
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerilogToken {
    Unknown,
    Module,
    Input,
    Output,
    Inout,
    Reg,
    Wire,
    Endmodule,
    Eof,
    Number,
    Ident,
    OpenPar,
    ClosePar,
    OpenBracket,
    CloseBracket,
    Semicolon,
    Colon,
    Comma,
    Error,
}

pub struct VerilogTokenizer {
    chars: Vec<char>,
    pos: usize,
    value: String,
    unread: Option<char>,
}

impl VerilogTokenizer {
    pub fn new(src: &str) -> Self {
        VerilogTokenizer {
            chars: src.chars().collect(),
            pos: 0,
            value: String::new(),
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

    fn is_ident(c: char) -> bool {
        c.is_ascii_alphabetic() || c == '_'
    }

    fn is_number(c: char) -> bool {
        c.is_ascii_digit()
    }

    pub fn look_end_module(&mut self) -> VerilogToken {
        loop {
            match self.next_token() {
                Ok(VerilogToken::Endmodule) => return VerilogToken::Endmodule,
                Ok(VerilogToken::Eof) => return VerilogToken::Eof,
                Ok(_) => {}
                Err(_) => return VerilogToken::Error,
            }
        }
    }

    pub fn next_token(&mut self) -> Result<VerilogToken, HdlError> {
        loop {
            let ch = self.read_char();
            if ch == Some('/') {
                let cc = self.read_char();
                match cc {
                    Some('*') => {
                        let mut has_asterisk = false;
                        loop {
                            let c = self.read_char();
                            match c {
                                None => return Err(HdlError::new("unexpected EOF")),
                                Some('/') if has_asterisk => break,
                                Some(c) => has_asterisk = c == '*',
                            }
                        }
                        continue;
                    }
                    Some('/') => {
                        let mut c = cc;
                        while c != Some('\n') && c.is_some() {
                            c = self.read_char();
                        }
                        continue;
                    }
                    other => {
                        self.unread_char(other);
                    }
                }
            }
            let Some(ch) = ch else {
                return Ok(VerilogToken::Eof);
            };
            self.value = ch.to_string();
            match ch {
                ' ' | '\t' | '\r' | '\n' => continue,
                '(' => return Ok(VerilogToken::OpenPar),
                ')' => return Ok(VerilogToken::ClosePar),
                '[' => return Ok(VerilogToken::OpenBracket),
                ']' => return Ok(VerilogToken::CloseBracket),
                ';' => return Ok(VerilogToken::Semicolon),
                ':' => return Ok(VerilogToken::Colon),
                ',' => return Ok(VerilogToken::Comma),
                '`' => {
                    let mut c = Some(ch);
                    while c != Some('\n') && c.is_some() {
                        c = self.read_char();
                    }
                    continue;
                }
                '\\' => {
                    let mut sb = String::new();
                    let mut c = Some(ch);
                    while c != Some(' ') && c != Some('\n') && c.is_some() {
                        sb.push(c.unwrap());
                        c = self.read_char();
                    }
                    if c != Some(' ') {
                        self.unread_char(c);
                    } else {
                        sb.push(' ');
                    }
                    self.value = sb;
                    return Ok(VerilogToken::Ident);
                }
                _ => {
                    if Self::is_number(ch) {
                        let mut sb = String::new();
                        let mut c = Some(ch);
                        while let Some(x) = c {
                            if Self::is_number(x) {
                                sb.push(x);
                                c = self.read_char();
                            } else {
                                break;
                            }
                        }
                        self.unread_char(c);
                        self.value = sb;
                        return Ok(VerilogToken::Number);
                    } else if Self::is_ident(ch) {
                        let mut sb = String::new();
                        let mut c = Some(ch);
                        while let Some(x) = c {
                            if Self::is_ident(x) || Self::is_number(x) || x == '$' {
                                sb.push(x);
                                c = self.read_char();
                            } else {
                                break;
                            }
                        }
                        self.unread_char(c);
                        self.value = sb;
                        return Ok(lookup_keyword(&self.value));
                    } else {
                        return Ok(VerilogToken::Unknown);
                    }
                }
            }
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }
}

fn lookup_keyword(s: &str) -> VerilogToken {
    match s {
        "module" => VerilogToken::Module,
        "input" => VerilogToken::Input,
        "output" => VerilogToken::Output,
        "inout" => VerilogToken::Inout,
        "reg" => VerilogToken::Reg,
        "wire" => VerilogToken::Wire,
        "endmodule" => VerilogToken::Endmodule,
        _ => VerilogToken::Ident,
    }
}

// ---------------------------------------------------------------------------
// Code loading and consistency checks
// ---------------------------------------------------------------------------

pub fn read_code_file(path: &Path) -> Result<String, HdlError> {
    std::fs::read_to_string(path)
        .map_err(|e| HdlError::new(format!("Error loading HDL file {}: {e}", path.display())))
}

fn resolve_file(root: Option<&Path>, name: &str) -> PathBuf {
    let p = Path::new(name);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    if let Some(root) = root {
        let joined = root.join(p);
        if joined.exists() {
            return joined;
        }
    }
    p.to_path_buf()
}

pub fn get_code(attrs: &Attrs, root: Option<&Path>) -> Result<String, HdlError> {
    if let Some(v) = attrs.get("Code") {
        return Ok(v.as_text().to_string());
    }
    if let Some(v) = attrs.get("CodeFile") {
        let name = v.as_text().trim();
        if !name.is_empty() {
            let path = resolve_file(root, name);
            return read_code_file(&path);
        }
    }
    Ok(String::new())
}

pub fn ensure_consistency_vhdl(attrs: &mut Attrs, root: Option<&Path>) -> bool {
    let Ok(code) = get_code(attrs, root) else {
        return false;
    };
    let mut st = VhdlTokenizer::new(&code);
    loop {
        if st.value().eq_ignore_ascii_case("entity") {
            break;
        }
        if st.next().is_err() {
            return false;
        }
    }
    let label = match st.consume_ident() {
        Ok(l) => l,
        Err(_) => return false,
    };
    if st.consume_ident_is("is").is_err()
        || st.consume_ident_is("port").is_err()
        || st.consume(VhdlToken::Open).is_err()
    {
        return false;
    }
    let mut in_ports = PortDefinition::default();
    let mut out_ports = PortDefinition::default();
    loop {
        if scan_vhdl_ports(&mut st, &mut in_ports, &mut out_ports).is_err() {
            return false;
        }
        match st.peek() {
            Ok(VhdlToken::Semicolon) => {
                if st.consume(VhdlToken::Semicolon).is_err() {
                    return false;
                }
            }
            _ => break,
        }
    }
    if st.consume(VhdlToken::Close).is_err() {
        return false;
    }
    if in_ports.size() > 0 && out_ports.size() > 0 {
        attrs.insert("Label", AttrValue::text(label));
        attrs.insert("externalInputs", AttrValue::text(in_ports.to_def_string()));
        attrs.insert(
            "externalOutputs",
            AttrValue::text(out_ports.to_def_string()),
        );
        true
    } else {
        false
    }
}

fn scan_vhdl_ports(
    st: &mut VhdlTokenizer,
    in_ports: &mut PortDefinition,
    out_ports: &mut PortDefinition,
) -> Result<(), HdlError> {
    let mut vars = vec![st.consume_ident()?];
    loop {
        match st.next()? {
            VhdlToken::Colon => {
                let dir = st.consume_ident()?.to_lowercase();
                match dir.as_str() {
                    "in" => scan_vhdl_port(st, &vars, in_ports)?,
                    "out" => scan_vhdl_port(st, &vars, out_ports)?,
                    _ => return Err(HdlError::new(format!("unexpected token {}", st.value()))),
                }
                return Ok(());
            }
            VhdlToken::Comma => vars.push(st.consume_ident()?),
            _ => return Err(HdlError::new(format!("unexpected token {}", st.value()))),
        }
    }
}

fn scan_vhdl_port(
    st: &mut VhdlTokenizer,
    vars: &[String],
    port: &mut PortDefinition,
) -> Result<(), HdlError> {
    match st.consume_ident()?.to_lowercase().as_str() {
        "std_logic" => {
            for v in vars {
                port.add_port(v.clone(), 1);
            }
            Ok(())
        }
        "std_logic_vector" => {
            st.consume(VhdlToken::Open)?;
            let upper = st.consume_number()?;
            st.consume_ident_is("downto")?;
            let lower = st.consume_number()?;
            st.consume(VhdlToken::Close)?;
            if lower != 0 {
                return Err(HdlError::new("lower is not zero"));
            }
            for v in vars {
                port.add_port(v.clone(), (upper + 1) as u32);
            }
            Ok(())
        }
        _ => Err(HdlError::new(format!("unexpected token {}", st.value()))),
    }
}

pub fn ensure_consistency_verilog(attrs: &mut Attrs, root: Option<&Path>) -> bool {
    let Ok(code) = get_code(attrs, root) else {
        return false;
    };
    let mut st = VerilogTokenizer::new(&code);
    let mut curr = match st.next_token() {
        Ok(t) => t,
        Err(_) => return false,
    };
    let mut match_tok = |expect: VerilogToken, st: &mut VerilogTokenizer| -> bool {
        if curr != expect {
            return false;
        }
        curr = match st.next_token() {
            Ok(t) => t,
            Err(_) => return false,
        };
        true
    };
    if !match_tok(VerilogToken::Module, &mut st) {
        return false;
    }
    let label = st.value().to_string();
    if !match_tok(VerilogToken::Ident, &mut st) {
        return false;
    }
    if !match_tok(VerilogToken::OpenPar, &mut st) {
        return false;
    }
    let mut in_ports = PortDefinition::default();
    let mut out_ports = PortDefinition::default();
    if scan_verilog_port_args(&mut st, &mut curr, &mut in_ports, &mut out_ports).is_err() {
        return false;
    }
    if curr == VerilogToken::Semicolon {
        if in_ports.size() == 0 && out_ports.size() == 0 {
            loop {
                curr = match st.next_token() {
                    Ok(t) => t,
                    Err(_) => return false,
                };
                if (curr == VerilogToken::Input || curr == VerilogToken::Output)
                    && scan_verilog_port(&mut st, &mut curr, &mut in_ports, &mut out_ports).is_err()
                {
                    return false;
                }
                if curr == VerilogToken::Endmodule || curr == VerilogToken::Eof {
                    break;
                }
            }
        }
    } else {
        return false;
    }
    if in_ports.size() > 0 && out_ports.size() > 0 {
        attrs.insert("Label", AttrValue::text(label));
        attrs.insert("externalInputs", AttrValue::text(in_ports.to_def_string()));
        attrs.insert(
            "externalOutputs",
            AttrValue::text(out_ports.to_def_string()),
        );
        true
    } else {
        false
    }
}

fn scan_verilog_port_args(
    st: &mut VerilogTokenizer,
    curr: &mut VerilogToken,
    in_ports: &mut PortDefinition,
    out_ports: &mut PortDefinition,
) -> Result<(), HdlError> {
    loop {
        match *curr {
            VerilogToken::Ident => {
                *curr = st.next_token()?;
            }
            VerilogToken::Input | VerilogToken::Output => {
                scan_verilog_port(st, curr, in_ports, out_ports)?;
            }
            VerilogToken::ClosePar => {
                *curr = st.next_token()?;
                return Ok(());
            }
            VerilogToken::Comma => {
                *curr = st.next_token()?;
            }
            _ => return Err(HdlError::new(format!("unexpected '{}'", st.value()))),
        }
    }
}

fn scan_verilog_port(
    st: &mut VerilogTokenizer,
    curr: &mut VerilogToken,
    in_ports: &mut PortDefinition,
    out_ports: &mut PortDefinition,
) -> Result<(), HdlError> {
    let is_input = match *curr {
        VerilogToken::Input => {
            *curr = st.next_token()?;
            if *curr == VerilogToken::Wire {
                *curr = st.next_token()?;
            }
            true
        }
        VerilogToken::Output => {
            *curr = st.next_token()?;
            if *curr == VerilogToken::Wire || *curr == VerilogToken::Reg {
                *curr = st.next_token()?;
            }
            false
        }
        _ => return Err(HdlError::new(format!("unexpected '{}'", st.value()))),
    };
    let mut bits = 1u32;
    if *curr == VerilogToken::OpenBracket {
        *curr = st.next_token()?;
        let range_start = st.value().to_string();
        if *curr != VerilogToken::Number {
            return Err(HdlError::new("a number expected"));
        }
        *curr = st.next_token()?;
        if *curr != VerilogToken::Colon {
            return Err(HdlError::new("':' expected"));
        }
        *curr = st.next_token()?;
        let range_end = st.value().to_string();
        if *curr != VerilogToken::Number {
            return Err(HdlError::new("a number expected"));
        }
        *curr = st.next_token()?;
        if *curr != VerilogToken::CloseBracket {
            return Err(HdlError::new("']' expected"));
        }
        *curr = st.next_token()?;
        let start: i32 = range_start.parse().unwrap_or(0);
        let end: i32 = range_end.parse().unwrap_or(0);
        bits = (start - end + 1).max(1) as u32;
    }
    let name = st.value().to_string();
    if *curr != VerilogToken::Ident {
        return Err(HdlError::new("identifier expected"));
    }
    *curr = st.next_token()?;
    if is_input {
        in_ports.add_port(name, bits);
    } else {
        out_ports.add_port(name, bits);
    }
    while *curr == VerilogToken::Comma {
        *curr = st.next_token()?;
        if *curr != VerilogToken::Ident {
            return Ok(());
        }
        let name = st.value().to_string();
        *curr = st.next_token()?;
        if is_input {
            in_ports.add_port(name, bits);
        } else {
            out_ports.add_port(name, bits);
        }
    }
    Ok(())
}

pub fn ensure_consistency(attrs: &mut Attrs, root: Option<&Path>) -> bool {
    match attrs
        .string_or("applicationType", "Generic")
        .to_lowercase()
        .as_str()
    {
        "ghdl" => ensure_consistency_vhdl(attrs, root),
        "iverilog" => ensure_consistency_verilog(attrs, root),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Process handling
// ---------------------------------------------------------------------------

pub fn start_process(dir: Option<&Path>, args: &[String]) -> Result<String, HdlError> {
    if args.is_empty() {
        return Err(HdlError::new("Could not start process: no arguments"));
    }
    let mut cmd = Command::new(&args[0]);
    cmd.args(&args[1..]);
    if let Some(d) = dir {
        cmd.current_dir(d);
    }
    let output = cmd
        .output()
        .map_err(|e| HdlError::new(format!("Could not start process {}: {e}", args.join(" "))))?;
    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        let code = output.status.code().unwrap_or(-1);
        return Err(HdlError::new(format!("Exit value not 0: {code}\n{text}")));
    }
    Ok(text)
}

/// Like [`start_process`] but kills the process after `timeout_secs` seconds
/// (Java `OSExecute.setTimeOutSec`; `<= 0` waits indefinitely).
pub fn start_process_with_timeout(
    dir: Option<&Path>,
    args: &[String],
    timeout_secs: i32,
) -> Result<String, HdlError> {
    let timeout = if timeout_secs > 0 {
        Some(Duration::from_secs(timeout_secs as u64))
    } else {
        None
    };
    digital_components::external::run_process(dir, args, timeout).map_err(HdlError::new)
}

pub fn remove_folder(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

pub fn join_strings(strings: &[String]) -> Option<String> {
    let mut sb = String::new();
    for s in strings {
        let t = s.trim();
        if !t.is_empty() {
            if !sb.is_empty() {
                sb.push('\n');
            }
            sb.push_str(t);
        }
    }
    if sb.is_empty() { None } else { Some(sb) }
}

pub fn create_vhdl(
    label: &str,
    code: &str,
    inputs: &PortDefinition,
    outputs: &PortDefinition,
    _root: Option<&Path>,
) -> Result<String, HdlError> {
    digital_components::external::create_vhdl_wrapper(
        label,
        code,
        &inputs.as_pairs(),
        &outputs.as_pairs(),
    )
    .map_err(HdlError::new)
}

pub fn create_verilog(
    label: &str,
    code: &str,
    inputs: &PortDefinition,
    outputs: &PortDefinition,
    _root: Option<&Path>,
) -> Result<String, HdlError> {
    digital_components::external::create_verilog_wrapper(
        label,
        code,
        &inputs.as_pairs(),
        &outputs.as_pairs(),
    )
    .map_err(HdlError::new)
}

pub fn create_vhdl_file(
    label: &str,
    code: &str,
    inputs: &PortDefinition,
    outputs: &PortDefinition,
    _root: Option<&Path>,
) -> Result<PathBuf, HdlError> {
    digital_components::external::create_vhdl_file(
        label,
        code,
        &inputs.as_pairs(),
        &outputs.as_pairs(),
    )
    .map_err(HdlError::new)
}

pub fn create_verilog_file(
    label: &str,
    code: &str,
    inputs: &PortDefinition,
    outputs: &PortDefinition,
    _root: Option<&Path>,
) -> Result<PathBuf, HdlError> {
    digital_components::external::create_verilog_file(
        label,
        code,
        &inputs.as_pairs(),
        &outputs.as_pairs(),
    )
    .map_err(HdlError::new)
}

// ---------------------------------------------------------------------------
// StdIO protocol
// ---------------------------------------------------------------------------

pub const STDIO_PREFIX: &str = "Digital:";

/// Formats values as the bit stream sent to the external process:
/// LSB first, `0`/`1`/`Z`, terminated by a newline.
pub fn format_values(values: &[(u64, u64, u32)]) -> String {
    let mut s = String::new();
    for &(value, high_z, bits) in values {
        for i in 0..bits {
            let mask = 1u64 << i;
            if high_z & mask != 0 {
                s.push('Z');
            } else if value & mask != 0 {
                s.push('1');
            } else {
                s.push('0');
            }
        }
    }
    s.push('\n');
    s
}

/// Parses a `Digital:` line into `(value, high_z)` pairs.
pub fn parse_values(line: &str, bits: &[u32]) -> Result<Vec<(u64, u64)>, HdlError> {
    let Some(rest) = line.strip_prefix(STDIO_PREFIX) else {
        return Err(HdlError::new("missing Digital: prefix"));
    };
    let chars: Vec<char> = rest.chars().collect();
    let mut pos = 0usize;
    let mut out = Vec::new();
    for &b in bits {
        if pos + b as usize > chars.len() {
            return Err(HdlError::new("Not enough data received!"));
        }
        let mut value = 0u64;
        let mut high_z = 0u64;
        let mut mask = 1u64;
        for _ in 0..b {
            let c = chars[pos];
            match c {
                'Z' | 'z' => high_z |= mask,
                'H' | '1' => value |= mask,
                'W' | 'X' | 'x' | 'U' | 'L' | '0' => {}
                other => {
                    return Err(HdlError::new(format!(
                        "Invalid character received: {other}"
                    )));
                }
            }
            mask <<= 1;
            pos += 1;
        }
        out.push((value, high_z));
    }
    Ok(out)
}

pub struct StdIoInterface {
    inner: digital_components::external::StdIoProcess,
}

impl StdIoInterface {
    pub fn new(child: Child) -> Result<Self, HdlError> {
        digital_components::external::StdIoProcess::new(child)
            .map(|inner| StdIoInterface { inner })
            .map_err(HdlError::new)
    }

    pub fn console_out(&self) -> String {
        self.inner.console_out()
    }

    pub fn console_out_no_warn(&self) -> String {
        self.inner.console_out_no_warn()
    }

    pub fn write_values(&mut self, values: &[(u64, u64, u32)]) -> Result<(), HdlError> {
        self.inner.write_values(values).map_err(HdlError::new)
    }

    pub fn read_values(&mut self, bits: &[u32]) -> Result<Vec<(u64, u64)>, HdlError> {
        self.inner.read_values(bits).map_err(HdlError::new)
    }

    pub fn close(&mut self) -> Result<(), HdlError> {
        self.inner.close().map_err(HdlError::new)
    }
}

// ---------------------------------------------------------------------------
// Applications
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationType {
    Generic,
    Ghdl,
    IVerilog,
}

impl ApplicationType {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "ghdl" => ApplicationType::Ghdl,
            "iverilog" => ApplicationType::IVerilog,
            _ => ApplicationType::Generic,
        }
    }
}

pub fn find_in_path(name: &str) -> Option<PathBuf> {
    if let Ok(p) = std::env::var(name.to_uppercase()) {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

pub struct ExternalSpec {
    pub label: String,
    pub code: String,
    pub inputs: PortDefinition,
    pub outputs: PortDefinition,
    pub app_type: ApplicationType,
    pub ghdl_options: String,
    pub iverilog_options: String,
    pub ghdl_path: Option<PathBuf>,
    pub iverilog_path: Option<PathBuf>,
}

impl ExternalSpec {
    pub fn from_attrs(attrs: &Attrs, root: Option<&Path>) -> Result<Self, HdlError> {
        let label = attrs.label();
        let code = get_code(attrs, root)?;
        let inputs = PortDefinition::parse(&attrs.string_or("externalInputs", "in"));
        let outputs = PortDefinition::parse(&attrs.string_or("externalOutputs", "out"));
        let app_type = ApplicationType::parse(&attrs.string_or("applicationType", "Generic"));
        let ghdl_options = attrs.string_or("ghdlOptions", "--std=08 --ieee=synopsys");
        let iverilog_options = attrs.string_or("iverilogOptions", "");
        let ghdl_path = digital_components::external::find_ghdl();
        let iverilog_path = digital_components::external::find_iverilog();
        Ok(ExternalSpec {
            label,
            code,
            inputs,
            outputs,
            app_type,
            ghdl_options,
            iverilog_options,
            ghdl_path,
            iverilog_path,
        })
    }

    pub fn start(&self, root: Option<&Path>) -> Result<StdIoInterface, HdlError> {
        if self.label.trim().is_empty() {
            return Err(HdlError::new("Empty label is not allowed!"));
        }
        match self.app_type {
            ApplicationType::Generic => self.start_generic(),
            ApplicationType::Ghdl => self.start_ghdl(root),
            ApplicationType::IVerilog => self.start_iverilog(root),
        }
    }

    fn start_generic(&self) -> Result<StdIoInterface, HdlError> {
        let args: Vec<&str> = self.code.split(' ').collect();
        if args.is_empty() || args[0].is_empty() {
            return Err(HdlError::new("Error creating process!"));
        }
        let child = Command::new(args[0])
            .args(&args[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| HdlError::new(format!("Error creating process! {e}")))?;
        StdIoInterface::new(child)
    }

    fn start_ghdl(&self, root: Option<&Path>) -> Result<StdIoInterface, HdlError> {
        let ghdl = self
            .ghdl_path
            .clone()
            .or_else(digital_components::external::find_ghdl)
            .unwrap_or_else(|| PathBuf::from("ghdl"));
        let file = create_vhdl_file(&self.label, &self.code, &self.inputs, &self.outputs, root)?;
        let dir = file.parent().map(|p| p.to_path_buf());
        let opts = Options::new().add_string(&self.ghdl_options);
        let mut args = vec![ghdl.display().to_string(), "-a".to_string()];
        args.extend(opts.list().iter().cloned());
        args.push(file.file_name().unwrap().to_string_lossy().to_string());
        if let Err(e) = start_process(dir.as_deref(), &args) {
            if let Some(d) = &dir {
                remove_folder(d);
            }
            if e.0.contains("Could not start process") {
                return Err(HdlError::new("GHDL is not installed!"));
            }
            return Err(e);
        }
        let mut args = vec![ghdl.display().to_string(), "-e".to_string()];
        args.extend(opts.list().iter().cloned());
        args.push("stdIOInterface".to_string());
        if let Err(e) = start_process(dir.as_deref(), &args) {
            if let Some(d) = &dir {
                remove_folder(d);
            }
            return Err(e);
        }
        let mut cmd = Command::new(&ghdl);
        cmd.arg("-r");
        for o in opts.list() {
            cmd.arg(o);
        }
        cmd.arg("stdIOInterface").arg("--unbuffered");
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(d) = &dir {
            cmd.current_dir(d);
        }
        let child = cmd.spawn().map_err(|e| {
            if let Some(d) = &dir {
                remove_folder(d);
            }
            HdlError::new(format!("GHDL is not installed! {e}"))
        })?;
        StdIoInterface::new(child)
    }

    fn start_iverilog(&self, root: Option<&Path>) -> Result<StdIoInterface, HdlError> {
        let iverilog = self
            .iverilog_path
            .clone()
            .or_else(digital_components::external::find_iverilog)
            .unwrap_or_else(|| PathBuf::from("iverilog"));
        let vvp =
            digital_components::external::find_vvp_for(Some(&iverilog)).unwrap_or_else(|| {
                iverilog
                    .parent()
                    .map(|p| p.join("vvp"))
                    .unwrap_or_else(|| PathBuf::from("vvp"))
            });
        let file = create_verilog_file(&self.label, &self.code, &self.inputs, &self.outputs, root)?;
        let dir = file.parent().map(|p| p.to_path_buf());
        let out_name = format!("{}.out", self.label);
        let opts = Options::new().add_string(&self.iverilog_options);
        let mut args = vec![
            iverilog.display().to_string(),
            "-tvvp".to_string(),
            "-o".to_string(),
            out_name.clone(),
        ];
        args.extend(opts.list().iter().cloned());
        args.push(file.file_name().unwrap().to_string_lossy().to_string());
        if let Err(e) = start_process(dir.as_deref(), &args) {
            if let Some(d) = &dir {
                remove_folder(d);
            }
            if e.0.contains("Could not start process") {
                return Err(HdlError::new("Icarus Verilog is not installed!"));
            }
            return Err(e);
        }
        let ivl_module_dir = iverilog
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.join("lib").join("ivl"))
            .unwrap_or_else(|| PathBuf::from("lib/ivl"));
        let mut cmd = Command::new(&vvp);
        cmd.arg("-M")
            .arg(&ivl_module_dir)
            .arg(&out_name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(d) = &dir {
            cmd.current_dir(d);
        }
        let child = cmd.spawn().map_err(|e| {
            if let Some(d) = &dir {
                remove_folder(d);
            }
            HdlError::new(format!("Icarus Verilog is not installed! {e}"))
        })?;
        StdIoInterface::new(child)
    }

    pub fn check_code(&self, root: Option<&Path>) -> Result<Option<String>, HdlError> {
        match self.app_type {
            ApplicationType::Generic => {
                let args: Vec<&str> = self.code.split(' ').collect();
                if args.is_empty() || args[0].is_empty() {
                    return Ok(Some(format!("Application file not found: {}", self.code)));
                }
                if !Path::new(args[0]).exists() {
                    return Ok(Some(format!("Application file not found: {}", args[0])));
                }
                Ok(None)
            }
            ApplicationType::Ghdl => {
                let ghdl = self
                    .ghdl_path
                    .clone()
                    .or_else(digital_components::external::find_ghdl)
                    .unwrap_or_else(|| PathBuf::from("ghdl"));
                let file =
                    create_vhdl_file(&self.label, &self.code, &self.inputs, &self.outputs, root)?;
                let dir = file.parent().map(|p| p.to_path_buf());
                let opts = Options::new().add_string(&self.ghdl_options);
                let mut args = vec![ghdl.display().to_string(), "-a".to_string()];
                args.extend(opts.list().iter().cloned());
                args.push(file.file_name().unwrap().to_string_lossy().to_string());
                let r1 = start_process(dir.as_deref(), &args);
                let mut args = vec![ghdl.display().to_string(), "-e".to_string()];
                args.extend(opts.list().iter().cloned());
                args.push("stdIOInterface".to_string());
                let r2 = start_process(dir.as_deref(), &args);
                if let Some(d) = &dir {
                    remove_folder(d);
                }
                let m1 = match r1 {
                    Ok(s) => s,
                    Err(e) if e.0.contains("Could not start process") => {
                        return Err(HdlError::new("GHDL is not installed!"));
                    }
                    Err(e) => return Err(e),
                };
                let m2 = r2?;
                Ok(join_strings(&[m1, m2]))
            }
            ApplicationType::IVerilog => {
                let iverilog = self
                    .iverilog_path
                    .clone()
                    .or_else(digital_components::external::find_iverilog)
                    .unwrap_or_else(|| PathBuf::from("iverilog"));
                let file = create_verilog_file(
                    &self.label,
                    &self.code,
                    &self.inputs,
                    &self.outputs,
                    root,
                )?;
                let dir = file.parent().map(|p| p.to_path_buf());
                let out_name = format!("{}.out", self.label);
                let opts = Options::new().add_string(&self.iverilog_options);
                let mut args = vec![
                    iverilog.display().to_string(),
                    "-tvvp".to_string(),
                    "-o".to_string(),
                    out_name,
                ];
                args.extend(opts.list().iter().cloned());
                args.push(file.file_name().unwrap().to_string_lossy().to_string());
                let r = start_process(dir.as_deref(), &args);
                if let Some(d) = &dir {
                    remove_folder(d);
                }
                match r {
                    Ok(s) => Ok(join_strings(&[s])),
                    Err(e) if e.0.contains("Could not start process") => {
                        Err(HdlError::new("Icarus Verilog is not installed!"))
                    }
                    Err(e) => Err(e),
                }
            }
        }
    }
}

pub fn start_external_from_attrs(
    attrs: &Attrs,
    root: Option<&Path>,
) -> Result<StdIoInterface, HdlError> {
    let spec = ExternalSpec::from_attrs(attrs, root)?;
    spec.start(root)
}

/// Reads a file into a string (helper for tests).
pub fn read_to_string(path: &Path) -> Result<String, HdlError> {
    let mut f = std::fs::File::open(path)
        .map_err(|e| HdlError::new(format!("could not open {}: {e}", path.display())))?;
    let mut s = String::new();
    f.read_to_string(&mut s)
        .map_err(|e| HdlError::new(format!("could not read {}: {e}", path.display())))?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::{eval_verilog_stdio_template, eval_vhdl_stdio_template};
    use crate::toolchain::attrs_from_pairs;
    use digital_hgs::Vm;

    #[test]
    fn wrappers_match_stdio_template_evaluator() {
        let inputs = PortDefinition::parse("a:4,b");
        let outputs = PortDefinition::parse("y:8");
        let vhdl_code = "entity foo is port (a : in std_logic_vector(3 downto 0); b : in std_logic; y : out std_logic_vector(7 downto 0)); end foo;";
        let verilog_code = "module foo(input [3:0] a, input b, output [7:0] y); endmodule";
        let mut vm = Vm::new();
        let expected_vhdl = eval_vhdl_stdio_template(
            "foo",
            vhdl_code,
            &inputs.as_pairs(),
            &outputs.as_pairs(),
            None,
            &mut vm,
        )
        .unwrap();
        let actual_vhdl = create_vhdl("foo", vhdl_code, &inputs, &outputs, None).unwrap();
        assert_eq!(actual_vhdl, expected_vhdl);
        let expected_verilog = eval_verilog_stdio_template(
            "foo",
            verilog_code,
            &inputs.as_pairs(),
            &outputs.as_pairs(),
            None,
            &mut vm,
        )
        .unwrap();
        let actual_verilog = create_verilog("foo", verilog_code, &inputs, &outputs, None).unwrap();
        assert_eq!(actual_verilog, expected_verilog);
    }

    #[test]
    fn external_spec_generic_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "digital_hdl_external_generic_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(windows)]
        let code = {
            let script = dir.join("echo.ps1");
            std::fs::write(
                &script,
                "while ($null -ne ($line = [Console]::In.ReadLine())) {\r\n    [Console]::Out.WriteLine(\"Digital:$line\")\r\n}\r\n",
            )
            .unwrap();
            format!(
                "powershell -NoProfile -ExecutionPolicy Bypass -File {}",
                script.display()
            )
        };
        #[cfg(not(windows))]
        let code = {
            let script = dir.join("echo.sh");
            std::fs::write(
                &script,
                "while IFS= read -r line; do printf 'Digital:%s\\n' \"$line\"; done\n",
            )
            .unwrap();
            format!("sh {}", script.display())
        };
        let attrs = attrs_from_pairs(&[
            ("Label", "ext"),
            ("applicationType", "Generic"),
            ("Code", &code),
            ("externalInputs", "a"),
            ("externalOutputs", "y"),
        ]);
        let spec = ExternalSpec::from_attrs(&attrs, None).unwrap();
        assert_eq!(spec.app_type, ApplicationType::Generic);
        let mut process = spec.start(None).unwrap();
        process.write_values(&[(1, 0, 1)]).unwrap();
        assert_eq!(process.read_values(&[1]).unwrap(), vec![(1, 0)]);
        process.write_values(&[(0, 0, 1)]).unwrap();
        assert_eq!(process.read_values(&[1]).unwrap(), vec![(0, 0)]);
        process.close().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
