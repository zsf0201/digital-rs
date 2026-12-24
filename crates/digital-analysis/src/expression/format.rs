//! Expression formatting (`analyse/expression/format`).

use super::text::{ExpressionToText, format_plain_text};
use super::{ContextFiller, Expression};

/// Java `FormatToExpression`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatToExpression {
    Java,
    Derive,
    Cupl,
    Logisim,
    Unicode,
    UnicodeNoAnd,
    Short,
    Shorter,
    Latex,
}

impl FormatToExpression {
    pub fn all() -> &'static [FormatToExpression] {
        &[
            FormatToExpression::Java,
            FormatToExpression::Derive,
            FormatToExpression::Cupl,
            FormatToExpression::Logisim,
            FormatToExpression::Unicode,
            FormatToExpression::UnicodeNoAnd,
            FormatToExpression::Short,
            FormatToExpression::Shorter,
            FormatToExpression::Latex,
        ]
    }

    pub fn or_string(self) -> &'static str {
        match self {
            FormatToExpression::Java => "||",
            FormatToExpression::Derive => "OR",
            FormatToExpression::Cupl => "#",
            FormatToExpression::Logisim => "+",
            FormatToExpression::Unicode => "∨",
            FormatToExpression::UnicodeNoAnd => "∨",
            FormatToExpression::Short => "+",
            FormatToExpression::Shorter => "+",
            FormatToExpression::Latex => "\\oder",
        }
    }

    pub fn and_string(self) -> &'static str {
        match self {
            FormatToExpression::Java => "&&",
            FormatToExpression::Derive => "AND",
            FormatToExpression::Cupl => "&",
            FormatToExpression::Logisim => "",
            FormatToExpression::Unicode => "∧",
            FormatToExpression::UnicodeNoAnd => "",
            FormatToExpression::Short => "*",
            FormatToExpression::Shorter => "",
            FormatToExpression::Latex => "\\und",
        }
    }

    pub fn xor_string(self) -> &'static str {
        match self {
            FormatToExpression::Java => "^",
            FormatToExpression::Derive => "XOR",
            FormatToExpression::Cupl => "$",
            FormatToExpression::Logisim => "^",
            FormatToExpression::Unicode => "⊻",
            FormatToExpression::UnicodeNoAnd => "⊻",
            FormatToExpression::Short => "^",
            FormatToExpression::Shorter => "^",
            FormatToExpression::Latex => "\\xoder",
        }
    }

    pub fn not_string(self) -> &'static str {
        match self {
            FormatToExpression::Java => "!",
            FormatToExpression::Derive => "NOT ",
            FormatToExpression::Cupl => "!",
            FormatToExpression::Logisim => "~",
            FormatToExpression::Unicode => "¬",
            FormatToExpression::UnicodeNoAnd => "¬",
            FormatToExpression::Short => "!",
            FormatToExpression::Shorter => "!",
            FormatToExpression::Latex => "",
        }
    }

    pub fn equal_string(self) -> &'static str {
        match self {
            FormatToExpression::Latex => "&=&",
            _ => "=",
        }
    }

    pub fn constant(self, value: bool) -> &'static str {
        match self {
            FormatToExpression::Cupl => {
                if value {
                    "'b'1"
                } else {
                    "'b'0"
                }
            }
            FormatToExpression::Unicode
            | FormatToExpression::UnicodeNoAnd
            | FormatToExpression::Short
            | FormatToExpression::Shorter
            | FormatToExpression::Latex => {
                if value {
                    "1"
                } else {
                    "0"
                }
            }
            _ => {
                if value {
                    "true"
                } else {
                    "false"
                }
            }
        }
    }

    pub fn keep_vars(self) -> bool {
        matches!(self, FormatToExpression::Cupl)
    }

    pub fn format(self, expression: &Expression) -> String {
        let mut conv = ExpressionToText::new();
        conv.set_format_identifiers(!self.keep_vars());
        let text = conv.create_text(expression, self);
        format_plain_text(&text, self)
    }
}

/// Java `FormatToTable`.
pub fn format_to_table(expression: &Expression) -> String {
    let mut cf = ContextFiller::from_expression(expression);
    let mut sb = String::new();
    for v in cf.vars() {
        sb.push_str(v);
    }
    sb.push_str("|Y\n");
    for i in 0..cf.row_count() {
        cf.set_context_to(i);
        for v in cf.vars() {
            let val = cf.get(v).unwrap_or(false);
            sb.push(if val { '1' } else { '0' });
        }
        let r = expression.calculate(&cf).unwrap_or(false);
        sb.push('|');
        sb.push(if r { '1' } else { '0' });
        sb.push('\n');
    }
    sb
}

/// Java `FormatToTableLatex`.
pub fn format_to_table_latex(expression: &Expression) -> String {
    let mut cf = ContextFiller::from_expression(expression);
    let mut sb = String::new();
    sb.push_str("\\begin{tabular}{");
    for _ in cf.vars() {
        sb.push('c');
    }
    sb.push_str("|c}\n");
    for v in cf.vars() {
        sb.push('$');
        sb.push_str(&super::text::format_latex_expression(
            &Expression::variable(v.clone()),
        ));
        sb.push_str("$&");
    }
    sb.push_str("$Y$\\\\\n");
    sb.push_str("\\hline\n");
    for i in 0..cf.row_count() {
        cf.set_context_to(i);
        for v in cf.vars() {
            let val = cf.get(v).unwrap_or(false);
            sb.push(if val { '1' } else { '0' });
            sb.push('&');
        }
        let r = expression.calculate(&cf).unwrap_or(false);
        sb.push(if r { '1' } else { '0' });
        sb.push_str("\\\\\n");
    }
    sb.push_str("\\end{tabular}\n");
    sb
}
