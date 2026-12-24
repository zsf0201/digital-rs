//! Pretty printer for generated HDL code (port of `hdl.printer.CodePrinter`).

use std::fmt;

/// Indentation-aware string builder. Mirrors Java `CodePrinter` /
/// `CodePrinterStr`: two spaces per indentation level, lazy indentation on
/// the first character of a line, optional line numbers.
#[derive(Clone, Debug)]
pub struct CodePrinter {
    out: String,
    indent_width: usize,
    ident: usize,
    new_line: bool,
    pos: usize,
    include_line_numbers: bool,
    line_number: usize,
}

impl Default for CodePrinter {
    fn default() -> Self {
        CodePrinter::new()
    }
}

impl CodePrinter {
    pub fn new() -> Self {
        CodePrinter::with_options(2, false)
    }

    pub fn with_line_numbers(include_line_numbers: bool) -> Self {
        CodePrinter::with_options(2, include_line_numbers)
    }

    pub fn with_options(indent_width: usize, include_line_numbers: bool) -> Self {
        let mut p = CodePrinter {
            out: String::new(),
            indent_width,
            ident: 0,
            new_line: true,
            pos: 0,
            include_line_numbers,
            line_number: 0,
        };
        if include_line_numbers {
            p.eol_written();
        }
        p
    }

    pub fn print(&mut self, s: &str) -> &mut Self {
        for c in s.chars() {
            self.print_char(c);
        }
        self
    }

    pub fn print_i64(&mut self, v: i64) -> &mut Self {
        self.print(&v.to_string())
    }

    pub fn print_u64(&mut self, v: u64) -> &mut Self {
        self.print(&v.to_string())
    }

    pub fn print_char(&mut self, c: char) -> &mut Self {
        if self.new_line && c != '\n' {
            self.pos = self.ident * self.indent_width;
            for _ in 0..self.pos {
                self.out.push(' ');
            }
            self.new_line = false;
        }
        self.out.push(c);
        self.pos += 1;
        if c == '\n' {
            self.new_line = true;
            self.eol_written();
        }
        self
    }

    fn eol_written(&mut self) {
        if self.include_line_numbers {
            self.line_number += 1;
            let s = self.line_number.to_string();
            for _ in 0..3usize.saturating_sub(s.len()) {
                self.out.push(' ');
            }
            self.out.push_str(&s);
            self.out.push(' ');
        }
    }

    pub fn println(&mut self, s: &str) -> &mut Self {
        self.print(s);
        self.print_char('\n')
    }

    pub fn println_empty(&mut self) -> &mut Self {
        self.print_char('\n')
    }

    pub fn eol(&mut self) -> &mut Self {
        self.print_char('\n')
    }

    pub fn inc(&mut self) -> &mut Self {
        self.ident += 1;
        self
    }

    pub fn dec(&mut self) -> &mut Self {
        if self.ident > 0 {
            self.ident -= 1;
        }
        self
    }

    /// Java `printComment`: prefixes every line of `comment` with
    /// `single_line_comment`.
    pub fn print_comment(&mut self, single_line_comment: &str, comment: &str) -> &mut Self {
        if comment.is_empty() {
            return self;
        }
        let start_pos = if self.new_line {
            self.ident * self.indent_width
        } else {
            self.pos
        };
        self.print(single_line_comment);
        for c in comment.chars() {
            self.print_char(c);
            if c == '\n' {
                let space_count = start_pos.saturating_sub(self.ident * self.indent_width);
                for _ in 0..space_count {
                    self.print_char(' ');
                }
                self.print(single_line_comment);
            }
        }
        self.print_char('\n')
    }

    pub fn as_str(&self) -> &str {
        &self.out
    }

    pub fn into_string(self) -> String {
        self.out
    }
}

impl fmt::Display for CodePrinter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.out)
    }
}

/// Separator helper (port of `vhdl2.Separator`).
pub struct Separator {
    sep: String,
    finalizer_separator: String,
    first: bool,
    line_finalizer: Option<String>,
}

impl Separator {
    pub fn new(sep: &str) -> Self {
        let finalizer_separator = sep.strip_suffix('\n').unwrap_or(sep).to_string();
        Separator {
            sep: sep.to_string(),
            finalizer_separator,
            first: true,
            line_finalizer: None,
        }
    }

    pub fn check(&mut self, out: &mut CodePrinter) {
        if self.first {
            self.first = false;
        } else if let Some(fin) = self.line_finalizer.take() {
            out.print(&self.finalizer_separator);
            out.print(&fin);
        } else {
            out.print(&self.sep);
        }
    }

    pub fn set_line_finalizer(&mut self, fin: impl Into<String>) {
        self.line_finalizer = Some(fin.into());
    }

    pub fn close(&mut self, out: &mut CodePrinter) {
        if let Some(fin) = self.line_finalizer.take() {
            out.print(&fin);
        }
    }
}
