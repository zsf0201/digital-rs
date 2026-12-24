use digital_analysis::PrimeSelector;
use digital_analysis::expression::format::{
    FormatToExpression, format_to_table, format_to_table_latex,
};
use digital_analysis::expression::parser::Parser;
use digital_analysis::expression::text::format_latex_expression;
use digital_analysis::expression::{Expression, vars_from};
use digital_analysis::quinemc::primeselector::PrimeSelectorDefault;
use digital_analysis::quinemc::{
    IndependentChecker, QuineMcCluskey, QuineMcCluskeyExam, TableReducer,
};
use digital_analysis::truth_table::{BoolTable, TruthTable};
use digital_analysis::{LabelNumbering, SplitPinString};

fn parse_one(s: &str) -> Expression {
    let mut p = Parser::new(s);
    let mut v = p.parse().unwrap();
    assert_eq!(v.len(), 1);
    v.pop().unwrap()
}

#[test]
fn parser_matches_java_oracle() {
    let cases: &[(&str, &str)] = &[
        ("C", "C"),
        ("A_1", "A_1"),
        ("A\\_1", "A\\_1"),
        ("a+b", "or(a,b)"),
        ("a#b", "or(a,b)"),
        ("a∨b", "or(a,b)"),
        ("a|b", "or(a,b)"),
        ("a||b", "or(a,b)"),
        ("a^b", "xor(a,b)"),
        ("a⊻b", "xor(a,b)"),
        ("a*b", "and(a,b)"),
        ("a∧b", "and(a,b)"),
        ("a&b", "and(a,b)"),
        ("a&&b", "and(a,b)"),
        ("a b", "and(a,b)"),
        ("a*(b+c)", "and(a,or(b,c))"),
        ("!a", "not(a)"),
        ("a'", "not(a)"),
        ("~a", "not(a)"),
        ("¬a", "not(a)"),
        ("1'", "false"),
        ("0'", "true"),
        ("0''", "false"),
        ("1''", "true"),
        ("a=b", "not(xor(a,b))"),
        ("a!=b", "xor(a,b)"),
        ("!(a=b)", "xor(a,b)"),
        ("(a=b)&(a=c)", "and(not(xor(a,b)),not(xor(a,c)))"),
        ("a=b & a=c", "and(not(xor(a,b)),not(xor(a,c)))"),
        ("a=1", "a"),
        ("a=0", "not(a)"),
        ("a!=0", "a"),
        ("a!=1", "not(a)"),
        ("a=1 & b=0", "and(a,not(b))"),
        ("a=1  b=0", "and(a,not(b))"),
        ("let u=a+b", "u=or(a,b)"),
        ("B*(B+A)*(B+C)*(A+B+C)", "and(or(A,B),or(A,B,C),B,or(B,C))"),
        ("B(B+A)(B+C)(A+B+C)", "and(or(A,B),or(A,B,C),B,or(B,C))"),
        (
            "(C ∨ B) ∧ (A ∨ C) ∧ (B ∨ ¬C) ∧ (C ∨ ¬A)",
            "and(or(A,C),or(not(A),C),or(B,C),or(B,not(C)))",
        ),
        ("a^1", "not(a)"),
        ("a^0", "a"),
        ("1^a", "not(a)"),
        ("0^a", "a"),
        ("0^0", "false"),
        ("1^1", "false"),
        ("1^0", "true"),
        ("0^1", "true"),
    ];
    for (input, expected) in cases {
        let e = parse_one(input);
        assert_eq!(e.to_string(), *expected, "input {input}");
    }
    let mut p = Parser::new("a,b,c");
    let list = p.parse().unwrap();
    assert_eq!(
        list.iter().map(|e| e.to_string()).collect::<Vec<_>>(),
        vec!["a", "b", "c"]
    );
    let mut p = Parser::new("let u=a,let v=b,let w=c");
    let list = p.parse().unwrap();
    assert_eq!(
        list.iter().map(|e| e.to_string()).collect::<Vec<_>>(),
        vec!["u=a", "v=b", "w=c"]
    );
    for bad in ["C+", "(C", "*C", "A )", "ö", "let u+a+b"] {
        let mut p = Parser::new(bad);
        assert!(p.parse().is_err(), "expected error for {bad}");
    }
}

#[test]
fn formatting_matches_java_oracle() {
    let fmts = FormatToExpression::all();
    let fmt = |e: &Expression, f: FormatToExpression| f.format(e);
    let a_n = Expression::variable("A_n");
    let a_pow_n = Expression::variable("A^n");
    let y_next = Expression::variable("Y^{n+1}");
    let a_esc = Expression::variable("A\\_1");
    let q0n = Expression::variable("Q_0^n");

    let check = |e: &Expression, expected: &[&str]| {
        for (f, exp) in fmts.iter().zip(expected.iter()) {
            assert_eq!(fmt(e, *f), *exp, "format {f:?} for {e}");
        }
    };
    check(
        &a_n,
        &["An", "An", "A_n", "An", "An", "An", "An", "An", "An"],
    );
    check(
        &a_pow_n,
        &["An", "An", "A^n", "An", "An", "An", "An", "An", "An"],
    );
    check(
        &y_next,
        &[
            "Yn+1", "Yn+1", "Y^{n+1}", "Yn+1", "Yn+1", "Yn+1", "Yn+1", "Yn+1", "Yn+1",
        ],
    );
    check(
        &a_esc,
        &[
            "A_1", "A_1", "A\\_1", "A_1", "A_1", "A_1", "A_1", "A_1", "A_1",
        ],
    );
    check(
        &q0n,
        &[
            "Q0n", "Q0n", "Q_0^n", "Q0n", "Q0n", "Q0n", "Q0n", "Q0n", "Q0n",
        ],
    );
    assert_eq!(format_latex_expression(&a_n), "A_n");
    assert_eq!(format_latex_expression(&a_pow_n), "A^n");
    assert_eq!(format_latex_expression(&y_next), "Y^{n+1}");
    assert_eq!(format_latex_expression(&a_esc), "A\\_1");
    assert_eq!(format_latex_expression(&q0n), "Q^n_0");

    let not_a_n = Expression::not(a_n.clone());
    check(
        &not_a_n,
        &[
            "!An", "NOT An", "!A_n", "~An", "¬An", "¬An", "!An", "!An", "An",
        ],
    );
    assert_eq!(format_latex_expression(&not_a_n), "\\overline{A_n}");

    let and_ab = Expression::and([a_n.clone(), Expression::variable("B")]).unwrap();
    check(
        &and_ab,
        &[
            "An && B",
            "An AND B",
            "A_n & B",
            "An B",
            "An ∧ B",
            "An B",
            "An * B",
            "An B",
            "An \\und B",
        ],
    );
    assert_eq!(format_latex_expression(&and_ab), "A_n \\und B");

    let named = Expression::named(
        "Y^{n+1}",
        Expression::and([a_n.clone(), Expression::not(Expression::variable("B_n"))]).unwrap(),
    );
    check(
        &named,
        &[
            "Yn+1 = An && !Bn",
            "Yn+1 = An AND NOT Bn",
            "Y^{n+1} = A_n & !B_n",
            "Yn+1 = An ~Bn",
            "Yn+1 = An ∧ ¬Bn",
            "Yn+1 = An ¬Bn",
            "Yn+1 = An * !Bn",
            "Yn+1 = An !Bn",
            "Yn+1 &=& An \\und Bn",
        ],
    );
    assert_eq!(
        format_latex_expression(&named),
        "Y^{n+1} &=& A_n \\und \\overline{B_n}"
    );

    let t = Expression::one();
    check(
        &t,
        &["true", "true", "'b'1", "true", "1", "1", "1", "1", "1"],
    );
    let f = Expression::zero();
    check(
        &f,
        &["false", "false", "'b'0", "false", "0", "0", "0", "0", "0"],
    );
    let nn = Expression::not(Expression::not(Expression::variable("A")));
    check(&nn, &["A", "A", "A", "A", "A", "A", "A", "A", "A"]);

    let not_and = Expression::not(
        Expression::and([Expression::variable("A"), Expression::variable("B")]).unwrap(),
    );
    check(
        &not_and,
        &[
            "!(A && B)",
            "NOT (A AND B)",
            "!(A & B)",
            "~(A B)",
            "¬(A ∧ B)",
            "¬(A B)",
            "!(A * B)",
            "!(A B)",
            "(A \\und B)",
        ],
    );
    assert_eq!(format_latex_expression(&not_and), "\\overline{A \\und B}");

    let not_or = Expression::not(
        Expression::or([Expression::variable("A"), Expression::variable("B")]).unwrap(),
    );
    check(
        &not_or,
        &[
            "!(A || B)",
            "NOT (A OR B)",
            "!(A # B)",
            "~(A + B)",
            "¬(A ∨ B)",
            "¬(A ∨ B)",
            "!(A + B)",
            "!(A + B)",
            "(A \\oder B)",
        ],
    );
    assert_eq!(format_latex_expression(&not_or), "\\overline{A \\oder B}");

    let xor = Expression::xor(Expression::variable("A"), Expression::variable("B"));
    check(
        &xor,
        &[
            "A ^ B",
            "A XOR B",
            "A $ B",
            "A ^ B",
            "A ⊻ B",
            "A ⊻ B",
            "A ^ B",
            "A ^ B",
            "A \\xoder B",
        ],
    );
    assert_eq!(format_latex_expression(&xor), "A \\xoder B");

    let not_xor = Expression::not(xor.clone());
    check(
        &not_xor,
        &[
            "!(A ^ B)",
            "NOT (A XOR B)",
            "!(A $ B)",
            "~(A ^ B)",
            "¬(A ⊻ B)",
            "¬(A ⊻ B)",
            "!(A ^ B)",
            "!(A ^ B)",
            "(A \\xoder B)",
        ],
    );
    assert_eq!(format_latex_expression(&not_xor), "\\overline{A \\xoder B}");

    let nested = Expression::or([
        Expression::and([Expression::variable("A"), Expression::variable("B")]).unwrap(),
        Expression::and([
            Expression::variable("C"),
            Expression::not(Expression::variable("D")),
        ])
        .unwrap(),
    ])
    .unwrap();
    check(
        &nested,
        &[
            "(A && B) || (C && !D)",
            "(A AND B) OR (C AND NOT D)",
            "(A & B) # (C & !D)",
            "(A B) + (C ~D)",
            "(A ∧ B) ∨ (C ∧ ¬D)",
            "(A B) ∨ (C ¬D)",
            "(A * B) + (C * !D)",
            "(A B) + (C !D)",
            "(A \\und B) \\oder (C \\und D)",
        ],
    );
    assert_eq!(
        format_latex_expression(&nested),
        "(A \\und B) \\oder (C \\und \\overline{D})"
    );

    let and_of_or = Expression::and([
        Expression::or([Expression::variable("A"), Expression::variable("B")]).unwrap(),
        Expression::variable("C"),
    ])
    .unwrap();
    check(
        &and_of_or,
        &[
            "(A || B) && C",
            "(A OR B) AND C",
            "(A # B) & C",
            "(A + B) C",
            "(A ∨ B) ∧ C",
            "(A ∨ B) C",
            "(A + B) * C",
            "(A + B) C",
            "(A \\oder B) \\und C",
        ],
    );
    assert_eq!(format_latex_expression(&and_of_or), "(A \\oder B) \\und C");

    let table = format_to_table(&and_ab);
    assert_eq!(table, "A_nB|Y\n00|0\n01|0\n10|0\n11|1\n");
    let latex = format_to_table_latex(&and_ab);
    assert!(latex.starts_with("\\begin{tabular}{cc|c}\n$A_n$&$B$&$Y$\\\\\n\\hline\n"));
}

#[test]
fn qmc_matches_java_oracle() {
    let mut q = QuineMcCluskey::new(vars_from(&["A", "B", "C"]));
    q.fill_table_with(&BoolTable::ByteArray(vec![1, 1, 0, 0, 1, 2, 2, 0]))
        .unwrap();
    let e = q.simplify_default().get_expression();
    assert_eq!(FormatToExpression::Java.format(&e), "!B");

    let mut q = QuineMcCluskey::new(vars_from(&["A", "B", "C", "D"]));
    q.fill_table_with(&BoolTable::ByteArray(vec![
        1, 1, 0, 0, 1, 1, 0, 1, 0, 0, 0, 0, 1, 1, 0, 1,
    ]))
    .unwrap();
    let e = q.simplify_default().get_expression();
    assert_eq!(
        FormatToExpression::Java.format(&e),
        "(!A && !C) || (B && D) || (B && !C)"
    );

    let mut q = QuineMcCluskey::new(vars_from(&["A", "B", "C"]));
    q.fill_table_with(&BoolTable::ByteArray(vec![0; 8]))
        .unwrap();
    assert_eq!(q.simplify_default().get_expression(), Expression::zero());

    let mut q = QuineMcCluskey::new(vars_from(&["A", "B", "C"]));
    q.fill_table_with(&BoolTable::ByteArray(vec![1; 8]))
        .unwrap();
    assert_eq!(q.simplify_default().get_expression(), Expression::one());

    let mut q = QuineMcCluskeyExam::new(vars_from(&["A", "B", "C"]));
    q.fill_table_with(&BoolTable::ByteArray(vec![0, 1, 1, 0, 0, 1, 1, 1]))
        .unwrap();
    let mut ps = PrimeSelectorDefault::new();
    q.simplify_with(&mut ps);
    let sols = ps.get_all_solutions().unwrap();
    assert_eq!(sols.len(), 2);

    let mut q = QuineMcCluskeyExam::new(vars_from(&["A", "B", "C", "D"]));
    q.fill_table_with(&BoolTable::ByteArray(vec![
        1, 2, 1, 1, 1, 0, 0, 0, 1, 1, 0, 1, 0, 0, 1, 1,
    ]))
    .unwrap();
    let mut ps = PrimeSelectorDefault::new();
    q.simplify_with(&mut ps);
    let sols = ps.get_all_solutions().unwrap();
    // Raw QuineMcCluskeyExam returns both minimal-term solutions; the
    // complexity filter of MinimizerQuineMcCluskeyExam is not ported yet.
    assert_eq!(sols.len(), 2);
}

#[test]
fn independent_checker_and_reducer() {
    let table = BoolTable::ByteArray(vec![0, 0, 1, 1]);
    let ic = IndependentChecker::new(&table);
    assert_eq!(ic.vars(), 2);
    assert!(!ic.is_independent_from(0));
    assert!(ic.is_independent_from(1));
    let reduced = ic.remove_var(1);
    assert_eq!(reduced, BoolTable::ByteArray(vec![0, 1]));

    let mut tr = TableReducer::new(
        vars_from(&["A", "B"]),
        BoolTable::ByteArray(vec![0, 0, 1, 1]),
    );
    assert!(tr.can_reduce());
    assert_eq!(tr.vars(), &["A".to_string()]);
    assert_eq!(tr.table(), &BoolTable::ByteArray(vec![0, 1]));
}

#[test]
fn truth_table_formats_and_roundtrip() {
    let mut tt = TruthTable::with_vars(vars_from(&["A", "B"]));
    tt.add_result_with_values("Y", BoolTable::ByteArray(vec![0, 1, 1, 0]));
    tt.add_result_with_values("X", BoolTable::ByteArray(vec![1, 2, 0, 1]));

    assert_eq!(
        tt.to_java_string(),
        "A\tB\tY\tX\t\n0\t0\t0\t1\t\n0\t1\t1\tx\t\n1\t0\t1\t0\t\n1\t1\t0\t1\t\n"
    );
    assert_eq!(
        tt.format_csv(),
        "A,B,,Y,X\n0,0,,0,1\n0,1,,1,X\n1,0,,1,0\n1,1,,0,1\n"
    );
    assert_eq!(
        tt.format_latex(),
        "\\begin{center}\n\\begin{tabular}{cc|cc}\n$A$&$B$&$Y$&$X$\\\\\n\\hline\n$0$&$0$&$0$&$1$\\\\\n$0$&$1$&$1$&-\\\\\n$1$&$0$&$1$&$0$\\\\\n$1$&$1$&$0$&$1$\\\\\n\\end{tabular}\n\\end{center}\n"
    );
    assert_eq!(tt.format_hex().unwrap(), "v2.0 raw\n2\n1\n1\n2\n");
    assert_eq!(
        tt.format_test_case(),
        "A B Y X \n\n 0 0 0 1\n 0 1 1 x\n 1 0 1 0\n 1 1 0 1\n"
    );

    let xml = tt.to_xml();
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<truthTable>"));
    let back = TruthTable::from_xml(&xml).unwrap();
    assert_eq!(back.get_var_names(), tt.get_var_names());
    assert_eq!(back.get_result_names(), tt.get_result_names());
    for r in 0..tt.result_count() {
        assert_eq!(
            back.get_result(r).to_byte_array(),
            tt.get_result(r).to_byte_array()
        );
    }

    let csv = tt.format_csv();
    let back = TruthTable::from_csv(&csv).unwrap();
    assert_eq!(back.get_result(0).to_byte_array(), vec![0, 1, 1, 0]);
    assert_eq!(back.get_result(1).to_byte_array(), vec![1, 2, 0, 1]);

    let mut t2 = TruthTable::new();
    t2.add_variable_auto();
    t2.add_result_auto();
    assert_eq!(t2.get_var_names(), vec!["A"]);
    assert_eq!(t2.get_result_names(), vec!["Y"]);
    t2.add_variable_auto();
    assert_eq!(t2.get_var_names(), vec!["A", "B"]);
    assert_eq!(t2.get_result(0).size(), 4);
}

#[test]
fn label_numbering_and_split_pin_string() {
    let ln = LabelNumbering::new("Q^n");
    assert_eq!(ln.create(|s| s == "Q^n"), "Q_1^n");
    assert_eq!(ln.create(|s| s == "Q^n" || s == "Q_1^n"), "Q_2^n");
    let ln = LabelNumbering::new("Q_1^n");
    assert_eq!(ln.create(|s| s == "Q_1^n"), "Q_11^n");
    let ln = LabelNumbering::new("Q_1n");
    assert_eq!(ln.create(|s| s == "Q_1n"), "Q_11n");

    let sp = SplitPinString::create(Some("1, 2;3"));
    assert_eq!(sp.get_pin(0), Some("1"));
    assert_eq!(sp.get_pin(1), Some("2"));
    assert_eq!(sp.get_pin(2), Some("3"));
    assert_eq!(sp.get_pin(3), None);
    let empty = SplitPinString::create(None);
    assert_eq!(empty.get_pin(0), None);
}
