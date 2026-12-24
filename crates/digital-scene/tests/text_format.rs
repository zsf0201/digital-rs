use digital_scene::text_format::{
    Text, TextStyle, format_latex, format_latex_str, format_plain, format_plain_str,
    format_plain_with_not, format_svg, format_svg_str, parse,
};

fn plain(src: &str) -> String {
    format_plain(&parse(src).unwrap())
}

fn latex(src: &str) -> String {
    format_latex(&parse(src).unwrap())
}

fn svg(src: &str) -> String {
    format_svg(&parse(src).unwrap())
}

#[test]
fn overline_subscript_superscript_combined() {
    assert_eq!(plain("~Q_{n+1}^1"), "¬Qn+11");
    assert_eq!(latex("~Q_{n+1}^1"), "$\\overline{Q}^1_{n+1}$");
    assert_eq!(
        svg("~Q_{n+1}^1"),
        "<tspan style=\"text-decoration:overline;\">Q</tspan>\
         <tspan style=\"font-size:80%;baseline-shift:sub;\">n+1</tspan>\
         <tspan style=\"font-size:80%;baseline-shift:super;\">1</tspan>"
    );
}

#[test]
fn index_order_and_accumulation() {
    // Plain and SVG emit sub then sup; LaTeX emits sup then sub.
    assert_eq!(plain("a_b^c"), "abc");
    assert_eq!(latex("a_b^c"), "$a^c_b$");
    assert_eq!(
        svg("a_b^c"),
        "a<tspan style=\"font-size:80%;baseline-shift:sub;\">b</tspan>\
         <tspan style=\"font-size:80%;baseline-shift:super;\">c</tspan>"
    );
    // Plain/SVG always emit sub then sup, so `a^b_c` prints "acb".
    assert_eq!(plain("a^b_c"), "acb");
    assert_eq!(latex("a^b_c"), "$a^b_c$");
    assert_eq!(plain("a_b_c"), "abc");
    assert_eq!(latex("a_b_c"), "$a_{bc}$");
    assert_eq!(plain("a^b^c"), "abc");
    assert_eq!(latex("a^b^c"), "$a^{bc}$");
    assert_eq!(latex("a_{10}"), "$a_{10}$");
    assert_eq!(latex("a_1^2"), "$a^2_1$");
    assert_eq!(
        svg("a_1^2"),
        "a<tspan style=\"font-size:80%;baseline-shift:sub;\">1</tspan>\
         <tspan style=\"font-size:80%;baseline-shift:super;\">2</tspan>"
    );
}

#[test]
fn overline_forms() {
    assert_eq!(plain("~Q"), "¬Q");
    assert_eq!(latex("~Q"), "$\\overline{\\mbox{Q}}$");
    assert_eq!(
        svg("~Q"),
        "<tspan style=\"text-decoration:overline;\">Q</tspan>"
    );

    // A single Simple inside braces stays Simple, so plain text adds no parens.
    assert_eq!(plain("~{AB}"), "¬AB");
    assert_eq!(latex("~{AB}"), "$\\overline{\\mbox{AB}}$");
    assert_eq!(
        svg("~{AB}"),
        "<tspan style=\"text-decoration:overline;\">AB</tspan>"
    );
    // Multi-element content is a Sentence and gets parentheses in plain text.
    assert_eq!(plain("~{A+B}"), "¬(A+B)");
    assert_eq!(latex("~{A+B}"), "$\\overline{\\mbox{A+B}}$");

    // Overline of an Index omits \mbox in LaTeX.
    assert_eq!(plain("~{Q_1}"), "¬Q1");
    assert_eq!(latex("~{Q_1}"), "$\\overline{Q_1}$");
    assert_eq!(
        svg("~{Q_1}"),
        "<tspan style=\"text-decoration:overline;\">Q\
         <tspan style=\"font-size:80%;baseline-shift:sub;\">1</tspan></tspan>"
    );

    // `~Q_1` parses as Index(Decorate(Q, OVERLINE), sub=1).
    assert_eq!(plain("~Q_1"), "¬Q1");
    assert_eq!(latex("~Q_1"), "$\\overline{Q}_1$");

    assert_eq!(plain("a~b"), "a¬b");
    assert_eq!(latex("a~b"), "a$\\overline{\\mbox{b}}$");
    assert_eq!(
        svg("a~b"),
        "a<tspan style=\"text-decoration:overline;\">b</tspan>"
    );
    assert_eq!(plain("a~{bc}"), "a¬bc");
    assert_eq!(latex("a~{bc}"), "a$\\overline{\\mbox{bc}}$");

    assert_eq!(format_plain_with_not(&parse("~Q").unwrap(), "!"), "!Q");
    assert_eq!(
        format_plain_with_not(&parse("~{A+B}").unwrap(), "!"),
        "!(A+B)"
    );
}

#[test]
fn math_mode_and_italics() {
    assert_eq!(plain("$x^2$"), "x2");
    assert_eq!(latex("$x^2$"), "$x^2$");
    assert_eq!(
        svg("$x^2$"),
        "<tspan style=\"font-style:italic;\">x\
         <tspan style=\"font-size:80%;baseline-shift:super;\">2</tspan></tspan>"
    );
    assert_eq!(plain("a$b$c"), "abc");
    assert_eq!(latex("a$b$c"), "a$b$c");
    assert_eq!(
        svg("a$b$c"),
        "a<tspan style=\"font-style:italic;\">b</tspan>c"
    );
    assert_eq!(latex("$a_b$"), "$a_b$");
    assert_eq!(
        svg("$a_b$"),
        "<tspan style=\"font-style:italic;\">a\
         <tspan style=\"font-size:80%;baseline-shift:sub;\">b</tspan></tspan>"
    );
}

#[test]
fn escapes_and_unknown_commands() {
    assert_eq!(plain("a\\_b"), "a_b");
    assert_eq!(latex("a\\_b"), "a\\_b");
    assert_eq!(svg("a\\_b"), "a_b");

    assert_eq!(plain("a\\^b"), "a^b");
    assert_eq!(latex("a\\^b"), "a^b");
    assert_eq!(svg("a\\^b"), "a^b");

    assert_eq!(plain("a\\\\b"), "a\\b");
    assert_eq!(latex("a\\\\b"), "a\\\\b");
    assert_eq!(svg("a\\\\b"), "a\\b");

    // `\&` is not an escape: the backslash stays literal, `&` is a Character.
    assert_eq!(plain("a\\&b"), "a\\&b");
    assert_eq!(latex("a\\&b"), "a\\&b");
    assert_eq!(svg("a\\&b"), "a\\&amp;b");

    assert_eq!(plain("\\alpha"), "\\alpha");
    assert_eq!(latex("\\alpha"), "\\alpha");
    assert_eq!(svg("\\alpha"), "\\alpha");
    assert_eq!(plain("\\sumx"), "\\sumx");
    assert_eq!(plain("\\foo bar"), "\\foo bar");
}

#[test]
fn commands_map_to_unicode_symbols() {
    assert_eq!(plain("\\sum x_i"), "∑xi");
    assert_eq!(latex("\\sum x_i"), "$\\sum$$x_i$");
    assert_eq!(
        svg("\\sum x_i"),
        "∑x<tspan style=\"font-size:80%;baseline-shift:sub;\">i</tspan>"
    );

    assert_eq!(plain("\\neg A"), "¬A");
    assert_eq!(latex("\\neg A"), "$\\neg{}$A");
    assert_eq!(plain("\\prod x"), "∏x");
    assert_eq!(plain("\\wedge x"), "∧x");
    assert_eq!(plain("\\vee x"), "∨x");
    assert_eq!(plain("\\oplus x"), "⊕x");
    assert_eq!(plain("\\odot x"), "⊙x");
    assert_eq!(plain("\\pm x"), "±x");
    assert_eq!(plain("\\mp x"), "∓x");
    assert_eq!(plain("\\div x"), "÷x");
    assert_eq!(plain("\\cdot x"), "·x");
    assert_eq!(plain("\\times x"), "×x");
    assert_eq!(plain("\\otimes x"), "⊗x");

    // A known command consumes exactly one following space.
    assert_eq!(plain("\\sum  x"), "∑ x");
    assert_eq!(latex("\\sum  x"), "$\\sum$ x");
    assert_eq!(plain("\\neg  A"), "¬ A");
    // A known command at EOF triggers the Java peekChar() quirk; the parser
    // trims trailing whitespace first, so `\neg ` fails as well.
    assert_eq!(parse("\\sum").unwrap_err().message(), "unexpected EOF");
    assert_eq!(parse("\\neg").unwrap_err().message(), "unexpected EOF");
    assert_eq!(parse("\\neg ").unwrap_err().message(), "unexpected EOF");
}

#[test]
fn special_characters_in_latex_and_svg() {
    assert_eq!(plain("a&b"), "a&b");
    // Master LaTeXFormatter keeps `&` in text mode and escapes it in math.
    assert_eq!(latex("a&b"), "a&b");
    assert_eq!(latex("$a&b$"), "$a\\ &\\ b$");
    assert_eq!(svg("a&b"), "a&amp;b");
    assert_eq!(
        svg("$a&b$"),
        "<tspan style=\"font-style:italic;\">a&amp;b</tspan>"
    );

    assert_eq!(latex("a<b>c"), "a\\textless{}b\\textgreater{}c");
    assert_eq!(latex("$a<b>c$"), "$a<b>c$");
    assert_eq!(svg("a<b>c"), "a&lt;b&gt;c");
    assert_eq!(plain("a<b>c"), "a<b>c");

    assert_eq!(latex("a|b"), "a|b");
    assert_eq!(latex("$a|b$"), "$a\\ |\\ b$");
    assert_eq!(latex("≥"), "$\\geq\\!\\!{}$");
    assert_eq!(latex("$≥$"), "$\\geq\\!\\!{}$");
    assert_eq!(svg("a\"b"), "a&quot;b");
    assert_eq!(latex("a\"b"), "a\"b");
}

#[test]
fn whitespace_and_empty_braces() {
    assert_eq!(plain("  a   b  "), "a b");
    assert_eq!(plain("a\nb"), "a b");
    assert_eq!(plain("a\t\tb"), "a b");
    assert_eq!(plain("a{}b"), "ab");
    assert_eq!(plain("a{} b"), "a b");
    assert_eq!(plain(""), "");
    assert_eq!(latex(""), "");
    assert_eq!(svg(""), "");
}

#[test]
fn parse_errors_match_java_messages() {
    assert_eq!(
        parse("_a").unwrap_err().message(),
        "no previous text element"
    );
    assert_eq!(
        parse("^a").unwrap_err().message(),
        "no previous text element"
    );
    assert_eq!(parse("$x").unwrap_err().message(), "unexpected EOF");
    assert_eq!(parse("{x}").unwrap_err().message(), "unexpected token }");
    assert_eq!(parse("a{").unwrap_err().message(), "unexpected EOF");
    assert_eq!(parse("a\\").unwrap_err().message(), "unexpected EOF");
    assert_eq!(parse("\\").unwrap_err().message(), "unexpected EOF");
    assert_eq!(parse("~").unwrap_err().message(), "unexpected EOF");
    assert_eq!(parse("~{a").unwrap_err().message(), "unexpected EOF");
    assert_eq!(parse("a_").unwrap_err().message(), "unexpected EOF");
    assert_eq!(parse("a^").unwrap_err().message(), "unexpected EOF");
}

#[test]
fn lossy_string_helpers_fall_back_to_raw_text() {
    assert_eq!(format_plain_str("~Q_1"), "¬Q1");
    assert_eq!(format_latex_str("~Q_1"), "$\\overline{Q}_1$");
    assert_eq!(
        format_svg_str("~Q_1"),
        "<tspan style=\"text-decoration:overline;\">Q</tspan><tspan style=\"font-size:80%;baseline-shift:sub;\">1</tspan>"
    );
    assert_eq!(format_plain_str("_a"), "_a");
    assert_eq!(format_latex_str("_a"), "_a");
    assert_eq!(format_svg_str("_<"), "_&lt;");
}

#[test]
fn text_tree_display_matches_java_to_string() {
    let text = parse("~Q_{n+1}^1").unwrap();
    assert_eq!(text.to_string(), "Decorate{Q, OVERLINE}^{1}_{n+1}");
    assert_eq!(
        Text::Decorate {
            style: TextStyle::Math,
            content: Box::new(Text::Simple("x".into())),
        }
        .to_string(),
        "Decorate{x, MATH}"
    );
    assert_eq!(parse("a b").unwrap().to_string(), "a b");
}
