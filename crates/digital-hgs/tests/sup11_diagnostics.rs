//! SUP-11: multi-error diagnostics, spans, JSON schema and default-text golden
//! checks for the HGS parser.

mod common;

use common::MockHost;
use digital_hgs::{
    Diagnostic, Env, Fix, Severity, Span, Vm, diagnostics_to_json, parse_program_diagnostics,
    parse_template_diagnostics,
};

// ---------------------------------------------------------------------------
// Minimal JSON parser used to validate the emitted JSON schema without
// adding a serde dependency to this crate.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_num(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    chars: Vec<char>,
    pos: usize,
    _src: &'a str,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            _src: src,
        }
    }
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }
    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
    }
    fn parse_value(&mut self) -> Result<Json, String> {
        self.skip_ws();
        match self.peek() {
            Some('[') => self.parse_array(),
            Some('{') => self.parse_object(),
            Some('"') => self.parse_string().map(Json::Str),
            Some('t') => self.expect_word("true", Json::Bool(true)),
            Some('f') => self.expect_word("false", Json::Bool(false)),
            Some('n') => self.expect_word("null", Json::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => self.parse_number(),
            other => Err(format!("unexpected char {other:?} at {}", self.pos)),
        }
    }
    fn expect_word(&mut self, word: &str, value: Json) -> Result<Json, String> {
        for expected in word.chars() {
            if self.bump() != Some(expected) {
                return Err(format!("expected {word} at {}", self.pos));
            }
        }
        Ok(value)
    }
    fn parse_number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        while matches!(self.peek(), Some('-' | '+' | '.' | 'e' | 'E' | '0'..='9')) {
            self.pos += 1;
        }
        let raw: String = self.chars[start..self.pos].iter().collect();
        raw.parse::<f64>()
            .map(Json::Num)
            .map_err(|e| format!("bad number {raw}: {e}"))
    }
    fn parse_string(&mut self) -> Result<String, String> {
        if self.bump() != Some('"') {
            return Err("expected quote".into());
        }
        let mut out = String::new();
        loop {
            let Some(c) = self.bump() else {
                return Err("unterminated string".into());
            };
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let Some(e) = self.bump() else {
                        return Err("unterminated escape".into());
                    };
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{08}'),
                        'f' => out.push('\u{0c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let mut hex = String::new();
                            for _ in 0..4 {
                                hex.push(self.bump().ok_or("short \\u escape")?);
                            }
                            let code = u32::from_str_radix(&hex, 16).map_err(|e| e.to_string())?;
                            out.push(char::from_u32(code).ok_or("invalid \\u scalar")?);
                        }
                        other => return Err(format!("bad escape \\{other}")),
                    }
                }
                c if (c as u32) < 0x20 => return Err("raw control char in string".into()),
                c => out.push(c),
            }
        }
    }
    fn parse_array(&mut self) -> Result<Json, String> {
        self.bump();
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.bump();
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.bump() {
                Some(',') => continue,
                Some(']') => return Ok(Json::Arr(items)),
                other => return Err(format!("expected , or ] got {other:?}")),
            }
        }
    }
    fn parse_object(&mut self) -> Result<Json, String> {
        self.bump();
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.bump();
            return Ok(Json::Obj(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bump() != Some(':') {
                return Err("expected :".into());
            }
            let value = self.parse_value()?;
            entries.push((key, value));
            self.skip_ws();
            match self.bump() {
                Some(',') => continue,
                Some('}') => return Ok(Json::Obj(entries)),
                other => return Err(format!("expected , or }} got {other:?}")),
            }
        }
    }
}

fn parse_json(src: &str) -> Json {
    let mut p = JsonParser::new(src);
    let v = p.parse_value().expect("valid JSON");
    p.skip_ws();
    assert_eq!(p.pos, p.chars.len(), "trailing JSON content in {src}");
    v
}

fn assert_schema(diags: &[Diagnostic], json: &str) {
    let parsed = parse_json(json);
    let arr = parsed.as_arr().expect("top-level JSON array");
    assert_eq!(arr.len(), diags.len());
    for (item, diag) in arr.iter().zip(diags) {
        let severity = item.get("severity").and_then(Json::as_str).unwrap();
        assert!(
            matches!(severity, "error" | "warning" | "info" | "hint"),
            "bad severity {severity}"
        );
        assert_eq!(severity, diag.severity.as_str());
        let code = item.get("code").and_then(Json::as_str).unwrap();
        assert!(!code.is_empty());
        assert!(code.starts_with("HGS"), "unexpected code {code}");
        let message = item.get("message").and_then(Json::as_str).unwrap();
        assert_eq!(message, diag.message);
        let span = item.get("span").expect("span object");
        let line = span.get("line").and_then(Json::as_num).unwrap();
        let column = span.get("column").and_then(Json::as_num).unwrap();
        let length = span.get("length").and_then(Json::as_num).unwrap();
        assert!(line >= 1.0 && column >= 1.0 && length >= 1.0);
        assert_eq!(line as u32, diag.span.line);
        assert_eq!(column as u32, diag.span.column);
        assert_eq!(length as u32, diag.span.length);
        let notes = item.get("notes").and_then(Json::as_arr).unwrap();
        assert_eq!(notes.len(), diag.notes.len());
        for (n, expected) in notes.iter().zip(&diag.notes) {
            assert_eq!(n.as_str().unwrap(), expected);
        }
        let fixes = item.get("fixes").and_then(Json::as_arr).unwrap();
        assert_eq!(fixes.len(), diag.fixes.len());
        for (f, expected) in fixes.iter().zip(&diag.fixes) {
            assert_eq!(
                f.get("title").and_then(Json::as_str).unwrap(),
                expected.title
            );
            assert_eq!(
                f.get("replacement").and_then(Json::as_str).unwrap(),
                expected.replacement
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

const TEN_ERROR_PROGRAM: &str = "\
a := 1
b := 2;
c := ;
d := 3;
e := 4 + ;
f := 5;
g := @;
h := 6;
i := 7
j := 8;
k := (1 + ;
l := 9;
m := 10
n := 11;
o := 12 * ;
p := 13;
q := 14
r := 15;
s := 16 + ;
t := 17;
";

#[test]
fn ten_syntax_errors_report_at_least_eight_with_spans() {
    let diags = parse_program_diagnostics(TEN_ERROR_PROGRAM);
    assert!(
        diags.len() >= 8,
        "expected >= 8 diagnostics, got {}: {diags:#?}",
        diags.len()
    );
    assert_eq!(
        diags.len(),
        10,
        "expected all 10 injected errors: {diags:#?}"
    );
    for d in &diags {
        assert_eq!(d.severity, Severity::Error);
        assert!(d.code.starts_with("HGS"));
        assert!(!d.message.is_empty());
        assert!(d.span.line >= 1);
        assert!(d.span.column >= 1);
        assert!(d.span.length >= 1);
    }
    // Spot-check exact 1-based line/column spans.
    let by_line: Vec<(u32, u32, &str)> = diags
        .iter()
        .map(|d| (d.span.line, d.span.column, d.message.as_str()))
        .collect();
    // `a := 1` (line 1) is missing `;`; the parser reports the next token `b`
    // on line 2 column 1 and offers an insertion fix.
    assert!(
        by_line
            .iter()
            .any(|(l, c, m)| *l == 2 && *c == 1 && m.contains("expected: SEMICOLON")),
        "{by_line:#?}"
    );
    // `c := ;` on line 3: the semicolon is at column 6.
    assert!(
        by_line
            .iter()
            .any(|(l, c, m)| *l == 3 && *c == 6 && m.contains("unexpected Token: SEMICOLON")),
        "{by_line:#?}"
    );
    // `g := @;` on line 7: the unknown token is at column 6.
    assert!(
        by_line
            .iter()
            .any(|(l, c, m)| *l == 7 && *c == 6 && m.contains("unexpected Token: @")),
        "{by_line:#?}"
    );
    // Missing-semicolon diagnostics carry a quick fix.
    let fix = diags
        .iter()
        .find(|d| d.message.contains("expected: SEMICOLON"))
        .and_then(|d| d.fixes.first())
        .expect("missing semicolon fix");
    assert_eq!(fix.replacement, ";");
    assert!(fix.title.contains(';'));
    // JSON schema and round-trip.
    let json = diagnostics_to_json(&diags);
    assert_schema(&diags, &json);
}

#[test]
fn template_ten_errors_report_at_least_eight() {
    let template = "\
A<? a := ; ?>B<? b := 1 ?>C<? c := 2; ?>D<? d := 3 ?>E<? e := ; ?>F<? f := 4; ?>\
G<? g := 5 ?>H<? h := 6; ?>I<? i := ; ?>J<? j := 7 ?>K<? k := 8; ?>L<? l := 9 ?>\
M<? m := 10; ?>N<? n := ; ?>O<? o := 11; ?>P<? p := 12 ?>Q<? q := 13; ?>";
    let diags = parse_template_diagnostics(template);
    assert!(
        diags.len() >= 8,
        "expected >= 8 template diagnostics, got {}: {diags:#?}",
        diags.len()
    );
    assert_eq!(
        diags.len(),
        10,
        "expected all 10 template errors: {diags:#?}"
    );
    for d in &diags {
        assert_eq!(d.severity, Severity::Error);
        assert!(d.span.line >= 1 && d.span.column >= 1 && d.span.length >= 1);
    }
    let json = diagnostics_to_json(&diags);
    assert_schema(&diags, &json);
}

#[test]
fn valid_programs_and_templates_have_no_diagnostics() {
    assert!(parse_program_diagnostics("").is_empty());
    assert!(parse_program_diagnostics("a := 1; b := a + 2; if (b > 1) { c := 3; }").is_empty());
    assert!(parse_template_diagnostics("plain text").is_empty());
    assert!(
        parse_template_diagnostics("A<? x := 1; ?>B<?= x ?>C").is_empty(),
        "valid template should have no diagnostics"
    );
    assert_eq!(diagnostics_to_json(&[]), "[]");
}

#[test]
fn json_escapes_special_characters() {
    let diag = Diagnostic {
        severity: Severity::Warning,
        code: "HGS999".to_string(),
        message: "quote \" backslash \\ newline \n tab \t ctrl \u{1} slash /".to_string(),
        span: Span::new(2, 3, 4),
        notes: vec!["note \"one\"\nline2".to_string()],
        fixes: vec![Fix {
            title: "fix \"it\"".to_string(),
            replacement: "a\\b".to_string(),
        }],
    };
    let json = diagnostics_to_json(std::slice::from_ref(&diag));
    assert_schema(std::slice::from_ref(&diag), &json);
    let parsed = parse_json(&json);
    let item = &parsed.as_arr().unwrap()[0];
    assert_eq!(item.get("message").unwrap().as_str().unwrap(), diag.message);
    assert_eq!(
        item.get("notes").unwrap().as_arr().unwrap()[0]
            .as_str()
            .unwrap(),
        diag.notes[0]
    );
}

#[test]
fn default_single_error_text_is_unchanged() {
    // Golden messages from the original single-error parser (Vm::run).
    let cases = [
        ("x := ;", "unexpected Token: SEMICOLON (line 1)"),
        ("x := 1", "expected: SEMICOLON, but found: EOF (line 1)"),
        (
            "if (x { }",
            "expected: CLOSE, but found: OPENBRACE (line 1)",
        ),
        ("x := \"abc", "EOF detected while scanning a string"),
        ("x := 0x;", "not a number: 0x (line 1)"),
        (
            "export x = 1;",
            "export is only allowed at variable declaration! (line 1)",
        ),
        ("x := 1; y := ;", "unexpected Token: SEMICOLON (line 1)"),
    ];
    for (code, expected) in cases {
        let mut vm = Vm::new();
        let mut env = Env::new();
        let mut host = MockHost::new();
        let err = vm
            .run(code, &mut env, &mut host)
            .expect_err("syntax error expected");
        assert_eq!(err.0, expected, "code: {code}");
    }
    // Template mode keeps the same single-error text.
    let mut vm = Vm::new();
    let mut env = Env::new();
    let mut host = MockHost::new();
    let err = vm
        .run_template("A<? x := ; ?>B", &mut env, &mut host)
        .expect_err("template syntax error expected");
    assert_eq!(err.0, "unexpected Token: SEMICOLON (line 1)");
}

#[test]
fn lexical_errors_are_recovered() {
    let diags = parse_program_diagnostics("a := \"bad\\q\";\nb := ;\n");
    assert!(diags.len() >= 2, "{diags:#?}");
    assert!(diags.iter().any(|d| d.code == "HGS005"), "{diags:#?}");
    assert!(diags.iter().any(|d| d.span.line == 2), "{diags:#?}");

    let unterminated = parse_program_diagnostics("a := \"unterminated");
    assert_eq!(unterminated.len(), 1, "{unterminated:#?}");
    assert_eq!(unterminated[0].code, "HGS004");
    assert_eq!(unterminated[0].span.line, 1);
    assert_eq!(unterminated[0].span.column, 6);
}

#[test]
fn recovery_does_not_lose_later_errors_in_blocks() {
    let code = "\
if (true) {
    a := ;
    b := 1
    c := 2;
}
d := ;
e := 3;
";
    let diags = parse_program_diagnostics(code);
    assert!(diags.len() >= 3, "{diags:#?}");
    // Errors inside the block and after it are all reported. The missing
    // semicolon on line 3 is reported at the next token `c` on line 4.
    assert!(diags.iter().any(|d| d.span.line == 2), "{diags:#?}");
    assert!(
        diags
            .iter()
            .any(|d| d.span.line == 4 && d.message.contains("expected: SEMICOLON")),
        "{diags:#?}"
    );
    assert!(diags.iter().any(|d| d.span.line == 6), "{diags:#?}");
}
