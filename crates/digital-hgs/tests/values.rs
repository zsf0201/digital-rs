mod common;

use common::*;
use digital_hgs::{Env, Value, Vm};

#[test]
fn arithmetic_precedence_and_associativity() {
    let env = must_run(
        "a := 1+2*3; b := (1+2)*3; c := 10-3-2; d := 16/4/2; \
         e := 1<<1+1; f := 1+1<<2; g := 1 | 2 ^ 3 & 1; h := 7 % 4;",
    );
    assert_eq!(int_var(&env, "a"), 7);
    assert_eq!(int_var(&env, "b"), 9);
    assert_eq!(int_var(&env, "c"), 5, "subtraction is left associative");
    assert_eq!(int_var(&env, "d"), 2, "division is left associative");
    assert_eq!(int_var(&env, "e"), 4, "1 << (1+1)");
    assert_eq!(
        int_var(&env, "f"),
        8,
        "(1+1) << 2: shift binds weaker than add"
    );
    assert_eq!(int_var(&env, "g"), 3, "3&1=1, 2^1=3, 1|3=3");
    assert_eq!(int_var(&env, "h"), 3);
}

#[test]
fn integer_arithmetic_wraps_like_java() {
    let env = must_run(
        "max := 9223372036854775807; \
         a := max + 1; \
         b := -9223372036854775807 - 2; \
         c := (max + 1) / 2;",
    );
    assert_eq!(int_var(&env, "a"), i64::MIN, "64 bit two's complement wrap");
    assert_eq!(int_var(&env, "b"), i64::MAX, "64 bit two's complement wrap");
    assert_eq!(int_var(&env, "c"), i64::MIN / 2);
}

#[test]
fn string_concatenation() {
    let env = must_run(
        r#"a := "in_"+3;
           b := 3+"x";
           c := "a"+true;
           d := "n"+1+2;
           e := "n"+("v" = "v");
           g := 1 = "1";"#,
    );
    assert_eq!(text_var(&env, "a"), "in_3");
    assert_eq!(text_var(&env, "b"), "3x");
    assert_eq!(text_var(&env, "c"), "atrue");
    assert_eq!(text_var(&env, "d"), "n12");
    assert_eq!(text_var(&env, "e"), "ntrue");
    assert!(bool_var(&env, "g"), "Int compared to its string form");

    // In Java's Value.add a Double operand wins over the String branch, so
    // concatenating a string with a double is an error, not "1.5".
    let e = must_err(r#"x := ""+1.5;"#);
    assert_eq!(e.0, "not a number: ; line 1");
    let e = must_err(r#"x := "n"+2.0;"#);
    assert_eq!(e.0, "not a number: n; line 1");
}

#[test]
fn shifts_and_unsigned_right_shift() {
    let env = must_run(
        "a := 1<<4; \
         b := -1>>1; \
         c := -8>>1; \
         d := 1<<65; \
         e := 8>>2; \
         g := -1>>64;",
    );
    assert_eq!(int_var(&env, "a"), 16);
    assert_eq!(int_var(&env, "b"), i64::MAX, ">> is Java >>> (unsigned)");
    assert_eq!(int_var(&env, "c"), 9_223_372_036_854_775_804_u64 as i64);
    assert_eq!(int_var(&env, "d"), 2, "shift count uses the low 6 bits");
    assert_eq!(int_var(&env, "e"), 2);
    assert_eq!(int_var(&env, "g"), -1);
}

#[test]
fn boolean_and_bitwise_operations() {
    let env = must_run(
        "x := 1 & 2; \
         y := (1=1) & (2=2); \
         z := true & 3; \
         w := false | 0; \
         v := 5 ^ 3; \
         u := (1=2) | (3=3); \
         t := true ^ true; \
         s := 1 & 0 | 2; \
         n := ~1; \
         nb := ~true; \
         l1 := !false; \
         l2 := !0; \
         neg := -(2-5); \
         nn := - -3;",
    );
    assert_eq!(int_var(&env, "x"), 0, "both numbers -> bitwise and");
    assert!(bool_var(&env, "y"));
    assert!(bool_var(&env, "z"), "bool + number -> boolean and");
    assert!(!bool_var(&env, "w"));
    assert_eq!(int_var(&env, "v"), 6, "both numbers -> bitwise xor");
    assert!(bool_var(&env, "u"));
    assert!(!bool_var(&env, "t"));
    assert_eq!(int_var(&env, "s"), 2);
    assert_eq!(int_var(&env, "n"), -2, "~ on a number is bitwise not");
    assert!(!bool_var(&env, "nb"), "~ on a bool is boolean not");
    assert!(bool_var(&env, "l1"));
    assert_eq!(int_var(&env, "l2"), -1, "! on a number is bitwise not too");
    assert_eq!(int_var(&env, "neg"), 3);
    assert_eq!(int_var(&env, "nn"), 3);
}

#[test]
fn gen_and_condition_mix() {
    // `(i=y) & ((args.inputs&1)=0)` from modify/genAnd.dig
    let (env, _) = run_with_args(
        "i := 2; y := 2; r := (i=y) & ((args.inputs&1)=0);",
        &[("inputs", Value::Int(8))],
    )
    .unwrap();
    assert!(bool_var(&env, "r"));
    let (env, _) = run_with_args(
        "i := 2; y := 2; r := (i=y) & ((args.inputs&1)=0);",
        &[("inputs", Value::Int(7))],
    )
    .unwrap();
    assert!(!bool_var(&env, "r"));
}

#[test]
fn logical_operators_do_not_short_circuit() {
    let e = must_err("x := false & (1/0=0);");
    assert!(
        e.0.contains("division by zero"),
        "right operand must be evaluated: {e}"
    );
    let e = must_err(r#"x := false & panic("rhs evaluated");"#);
    assert_eq!(e.0, "rhs evaluated; line 1");
    // left operand error also surfaces even with true on the right
    let e = must_err("x := (1/0=0) | true;");
    assert!(e.0.contains("division by zero"), "{e}");
}

#[test]
fn equality_versus_declaration() {
    let env = must_run(
        r#"x := 1;
           x = 2;
           same := (x = 2);
           other := (x = 1);
           str := (1 = "1");
           boolean := (1 = true);
           dbl := (1.0 = 1);
           dbl2 := (1.5 = 1.5);
           dbl3 := (1.00 = 1.0);
           less := ("abc" < "abd");
           le := (2 <= 2);
           ge := (3 >= 4);
           gt := (4 > 3);
           ne := (1 != 2);
           ne2 := (1 != 1);"#,
    );
    assert_eq!(int_var(&env, "x"), 2);
    assert!(bool_var(&env, "same"));
    assert!(!bool_var(&env, "other"));
    assert!(bool_var(&env, "str"));
    assert!(
        !bool_var(&env, "boolean"),
        "Long and Boolean are never equal"
    );
    assert!(!bool_var(&env, "dbl"), "Double and Long are never equal");
    assert!(bool_var(&env, "dbl2"));
    assert!(bool_var(&env, "dbl3"));
    assert!(bool_var(&env, "less"));
    assert!(bool_var(&env, "le"));
    assert!(!bool_var(&env, "ge"));
    assert!(bool_var(&env, "gt"));
    assert!(bool_var(&env, "ne"));
    assert!(!bool_var(&env, "ne2"));

    let e = must_err("x:=1; x:=2;");
    assert_eq!(e.0, "Variable 'x' already declared!; line 1");
}

#[test]
fn division_and_modulo() {
    let env =
        must_run("a := 7/2; b := -7/2; c := -7%2; d := 7%2; e := 5.5%2; f := 7.0/2; g := 2.5+1;");
    assert_eq!(int_var(&env, "a"), 3);
    assert_eq!(int_var(&env, "b"), -3);
    assert_eq!(int_var(&env, "c"), -1, "remainder sign follows dividend");
    assert_eq!(int_var(&env, "d"), 1);
    assert_eq!(int_var(&env, "e"), 1, "% truncates doubles via toLong");
    match env.get("f") {
        Some(Value::Double(d)) => assert_eq!(*d, 3.5),
        other => panic!("expected Double, got {other:?}"),
    }
    match env.get("g") {
        Some(Value::Double(d)) => assert_eq!(*d, 3.5),
        other => panic!("expected Double, got {other:?}"),
    }

    for code in ["x := 1/0;", "x := 1%0;", "x := 5/0;"] {
        let e = must_err(code);
        assert!(
            e.0.contains("division by zero"),
            "{code} -> unexpected error {e}"
        );
    }
    // double division by zero yields infinity like Java
    let env = must_run("x := 1.0/0;");
    assert!(matches!(env.get("x"), Some(Value::Double(d)) if d.is_infinite()));
}

#[test]
fn builtins_math() {
    let env = must_run(
        "m := min(3,1,2); \
         m2 := max(3,1,2); \
         a1 := abs(-4); \
         a2 := abs(-2.5); \
         c := ceil(1.2); \
         f := floor(1.8); \
         r := round(1.5); \
         r2 := round(2.4); \
         r3 := round(-1.5); \
         i1 := int(3.9); \
         i2 := int(-3.9); \
         fl := float(3); \
         bits := bitsNeededFor(0)+bitsNeededFor(1)+bitsNeededFor(2)+bitsNeededFor(3)+bitsNeededFor(4)+bitsNeededFor(16)+bitsNeededFor(17);",
    );
    assert_eq!(int_var(&env, "m"), 1);
    assert_eq!(int_var(&env, "m2"), 3);
    assert_eq!(int_var(&env, "a1"), 4);
    assert_eq!(env.get("a2"), Some(&Value::Double(2.5)));
    assert_eq!(int_var(&env, "c"), 2);
    assert_eq!(int_var(&env, "f"), 1);
    assert_eq!(int_var(&env, "r"), 2);
    assert_eq!(int_var(&env, "r2"), 2);
    assert_eq!(int_var(&env, "r3"), -1);
    assert_eq!(int_var(&env, "i1"), 3);
    assert_eq!(int_var(&env, "i2"), -3);
    assert_eq!(env.get("fl"), Some(&Value::Double(3.0)));
    assert_eq!(int_var(&env, "bits"), 1 + 1 + 2 + 2 + 3 + 5 + 5);

    let env = must_run("m := min(2, 1.5); x := bitsNeededFor(2);");
    assert_eq!(env.get("m"), Some(&Value::Double(1.5)));
    assert_eq!(int_var(&env, "x"), 2);

    for (code, expected) in [
        (
            "x := bitsNeededFor();",
            "wrong number of arguments! found: 0, expected: 1; line 1",
        ),
        (
            "x := bitsNeededFor(1, 2);",
            "wrong number of arguments! found: 2, expected: 1; line 1",
        ),
        (
            "x := int();",
            "wrong number of arguments! found: 0, expected: 1; line 1",
        ),
        ("x := bitsNeededFor(\"a\");", "not a number: a; line 1"),
    ] {
        let e = must_err(code);
        assert_eq!(e.0, expected, "code: {code}");
    }
}

#[test]
fn builtins_strings_and_lists() {
    let env = must_run(
        r#"st := startsWith("hello", "he");
           st2 := startsWith("hello", "x");
           sz := sizeOf([1,2,3]);
           sp := splitString("a, b;c");
           sp1 := sp[1];
           sp_len := sizeOf(sp);
           id := identifier("12ab-cd");
           st_num := startsWith(1234, "12");
           present := isPresent(1/1);
           missing := isPresent(nope);
           "#
        .trim(),
    );
    assert!(bool_var(&env, "st"));
    assert!(!bool_var(&env, "st2"));
    assert_eq!(int_var(&env, "sz"), 3);
    assert_eq!(text_var(&env, "sp1"), "b");
    assert_eq!(int_var(&env, "sp_len"), 3);
    assert_eq!(text_var(&env, "id"), "n12abcd");
    assert!(bool_var(&env, "st_num"));
    assert!(bool_var(&env, "present"));
    assert!(!bool_var(&env, "missing"));
}

#[test]
fn random_is_reproducible_and_bounded() {
    let code = "r1 := random(10); r2 := random(1000); r3 := random(7);";
    let a = must_run(code);
    let b = must_run(code);
    for name in ["r1", "r2", "r3"] {
        assert_eq!(a.get(name), b.get(name), "same seed -> same sequence");
    }
    let r1 = int_var(&a, "r1");
    assert!((0..10).contains(&r1));
    let r2 = int_var(&a, "r2");
    assert!((0..1000).contains(&r2));

    for code in ["x := random(0);", "x := random(-3);"] {
        let e = must_err(code);
        assert!(e.0.contains("positive"), "{code} -> {e}");
    }
    let e = must_err("x := random();");
    assert_eq!(
        e.0,
        "wrong number of arguments! found: 0, expected: 1; line 1"
    );
}

#[test]
fn list_and_map_literals() {
    let env = must_run(
        r#"l := [1, 2+3, "x"];
           a := l[0];
           b := l[1];
           c := l[2];
           l[1] = 9;
           d := l[1];
           l[3] := "appended";
           e := l[3];
           n := sizeOf(l);
           m := {a: 1, b: "x"};
           v1 := m.a;
           v2 := m.b;
           m.b = "y";
           m.c := 3;
           v3 := m.b;
           v4 := m.c;
           m.a = "str";
           v6 := m.a;
           dup := {k: 1, k: 2};
           v5 := dup.k;
           nested := {inner: [10, 20]};
           nested.inner[1] = 21;
           v7 := nested.inner[1];"#,
    );
    assert_eq!(int_var(&env, "a"), 1);
    assert_eq!(int_var(&env, "b"), 5);
    assert_eq!(text_var(&env, "c"), "x");
    assert_eq!(int_var(&env, "d"), 9);
    assert_eq!(text_var(&env, "e"), "appended");
    assert_eq!(int_var(&env, "n"), 4);
    assert_eq!(int_var(&env, "v1"), 1);
    assert_eq!(text_var(&env, "v2"), "x");
    assert_eq!(text_var(&env, "v3"), "y");
    assert_eq!(int_var(&env, "v4"), 3);
    assert_eq!(text_var(&env, "v6"), "str");
    assert_eq!(int_var(&env, "v5"), 2);
    assert_eq!(int_var(&env, "v7"), 21);

    let e = must_err("m := {a:1}; v := m.b;");
    assert_eq!(e.0, "Value 'b' is not available in the struct!; line 1");
    let e = must_err("m := {a:1}; m.b = 2;");
    assert_eq!(e.0, "Value 'b' not declared in struct!; line 1");
    let e = must_err("m := {a:1}; m.a := 2;");
    assert_eq!(e.0, "Value 'a' redeclared in struct!; line 1");
    let e = must_err("l := [1]; v := l[2];");
    assert_eq!(e.0, "Index out of bounds: 2; line 1");
    let e = must_err("l := [1]; l[-1] = 0;");
    assert_eq!(e.0, "Index out of bounds: -1; line 1");
    let e = must_err("l := [1]; l[2] := 5;");
    assert_eq!(e.0, "Index out of bounds: 2; line 1");
    let e = must_err("x := 1; y := x[0];");
    assert_eq!(e.0, "must be an array, is a Long; line 1");
}

#[test]
fn errors_use_java_wording() {
    let e = must_err("x := y;");
    assert_eq!(e.0, "Variable not found: y; line 1");
    let e = must_err("x = 1;");
    assert_eq!(e.0, "Variable 'x' not declared!; line 1");
    let e = must_err("x := 1; x = true;");
    assert_eq!(
        e.0,
        "Variable 'x' has wrong type. Needs to be Long, is Boolean; line 1"
    );
    let e = must_err("x := true; x = 1;");
    assert_eq!(
        e.0,
        "Variable 'x' has wrong type. Needs to be Boolean, is Long; line 1"
    );
    let e = must_err("x := 1; x = 1.5;");
    assert_eq!(
        e.0,
        "Variable 'x' has wrong type. Needs to be Long, is Double; line 1"
    );
    let e = must_err("x := 1; x();");
    assert!(e.0.contains("is not a function!"), "{e}");
    let e = must_err(r#"x := 1; x("a");"#);
    assert!(e.0.contains("is not a function!"), "{e}");
}

#[test]
fn null_operands_error_instead_of_panicking() {
    for code in [
        "x := n + 1;",
        "x := 1 + n;",
        "x := n - 1;",
        "x := n * 2;",
        "x := n / 2;",
        "x := n % 2;",
        "x := n & 1;",
        "x := n | 1;",
        "x := n ^ 1;",
        "x := -n;",
        "x := ~n;",
        "x := n < 1;",
        "x := n = n;",
        "x := n != n;",
        "x := \"s\" + n;",
        "if (n) { x := 1; }",
        "while (n) { }",
        "x := 1; x = n;",
        "x := min(1, n);",
        "x := int(n);",
    ] {
        let mut host = MockHost::new();
        let mut env = Env::new();
        env.set("n", Value::Null);
        let mut vm = Vm::new();
        let res = vm.run(code, &mut env, &mut host);
        assert!(res.is_err(), "expected error for `{code}`");
    }

    // declaring a null value is allowed (Java `:=` has no null check), but
    // any later use is an error.
    let mut host = MockHost::new();
    let mut env = Env::new();
    env.set("n", Value::Null);
    let mut vm = Vm::new();
    vm.run("x := n;", &mut env, &mut host).unwrap();
    assert_eq!(env.get("x"), Some(&Value::Null));
    let e = vm.run("y := x + 1;", &mut env, &mut host).unwrap_err();
    assert!(e.0.contains("null"), "{e}");
}

#[test]
fn parse_errors_are_reported() {
    for code in [
        "x := ;",
        "x := 1",
        "if (true { x := 1; }",
        "x := (1 + 2;",
        "x := [1, 2;",
        "x := {a 1};",
        "x := 1 + ;",
        "x := 08;",
        "x := 1abc;",
        "x := @;",
        "for (i:=0; i<3; i++)",
        "export x = 1;",
        "x := \"abc;",
        "x := 'abc;",
        "x := \"a\\q\";",
        "export 1;",
    ] {
        let res = run_fresh(code);
        assert!(res.is_err(), "expected parse error for `{code}`");
    }
    let e = must_err("export 1;");
    assert_eq!(e.0, "export must be followed by an identifier! (line 1)");
    let e = must_err("export x = 1;");
    assert_eq!(
        e.0,
        "export is only allowed at variable declaration! (line 1)"
    );
    let e = must_err("x := 08;");
    assert!(e.0.starts_with("not a number: 08"), "{e}");
}
