mod common;

use common::*;
use digital_hgs::{Env, Value, Vm};

#[test]
fn if_else_nesting_and_single_statements() {
    let code = r#"
        y := args.y;
        r := 0;
        if (args.x > 5) {
            r = 1;
            if (y = 1) r = 2; else r = 3;
        } else r = 4;
    "#;
    for (x, y, expected) in [
        (10, 1, 2),
        (10, 0, 3),
        (2, 1, 4),
        (2, 0, 4),
        (5, 1, 4),
        (6, 0, 3),
    ] {
        let (env, _) = run_with_args(code, &[("x", Value::Int(x)), ("y", Value::Int(y))]).unwrap();
        assert_eq!(int_var(&env, "r"), expected, "x={x}, y={y}");
    }

    // conditions are converted with Value.toBool: 0 is false, any other
    // number is true; if without else leaves things alone when false.
    let env = must_run("r := 0; if (1) r = 5; if (0) r = 7; x := r;");
    assert_eq!(int_var(&env, "x"), 5);

    // dangling else binds to the nearest if
    let env = must_run("r := 0; if (false) if (true) r = 1; else r = 2; x := r;");
    assert_eq!(int_var(&env, "x"), 0);
    let env = must_run("r := 0; if (true) if (false) r = 1; else r = 2; x := r;");
    assert_eq!(int_var(&env, "x"), 2);
}

#[test]
fn block_does_not_create_a_scope() {
    let env = must_run("{ a := 1; b := 2; } x := a + b;");
    assert_eq!(int_var(&env, "a"), 1);
    assert_eq!(int_var(&env, "b"), 2);
    assert_eq!(int_var(&env, "x"), 3);

    // nested blocks behave the same way
    let env = must_run("{ { c := 7; } d := c; }");
    assert_eq!(int_var(&env, "c"), 7);
    assert_eq!(int_var(&env, "d"), 7);
}

#[test]
fn if_branch_has_its_own_scope() {
    // assignment modifies the outer variable...
    let env = must_run("a := 5; if (true) { a = 3; } x := a;");
    assert_eq!(int_var(&env, "x"), 3);

    // ...but := declares a shadowing variable in the branch scope
    let env = must_run("a := 5; if (true) { a := 3; b := 4; } x := a;");
    assert_eq!(int_var(&env, "x"), 5);
    assert!(env.get("b").is_none(), "branch declarations must not leak");

    // single-statement branch without braces is scoped as well
    let env = must_run("if (true) z := 1; y := 2;");
    assert!(env.get("z").is_none());
    assert_eq!(int_var(&env, "y"), 2);
    let e = must_err("if (true) z := 1; y := z;");
    assert_eq!(e.0, "Variable not found: z; line 1");

    // else branch declarations do not leak either
    let env = must_run("if (false) { q := 1; } else { w := 2; } r := 3;");
    assert!(env.get("q").is_none());
    assert!(env.get("w").is_none());
    assert_eq!(int_var(&env, "r"), 3);
}

#[test]
fn for_loop_basics_and_scopes() {
    let env = must_run(
        "s := 0; \
         for (i := 0; i < 5; i++) { x := i * 2; s = s + x; } \
         total := s;",
    );
    assert_eq!(int_var(&env, "total"), 20);
    assert!(env.get("i").is_none(), "for variable must not leak");
    assert!(env.get("x").is_none(), "body variable must not leak");
    assert!(env.get("s").is_some(), "outer variable stays in root");

    // body without braces
    let env = must_run("s := 0; for (i := 0; i < 4; i++) s = s + i; x := s;");
    assert_eq!(int_var(&env, "x"), 6);

    // inc can be an assignment statement
    let env = must_run("s := 0; for (i := 0; i < 4; i = i + 1) s = s + i; x := s;");
    assert_eq!(int_var(&env, "x"), 6);

    // nested loops with fresh body scopes
    let env = must_run(
        "total := 0; \
         for (i := 0; i < 3; i++) { for (j := 0; j < 2; j++) { total = total + 1; } } \
         t := total;",
    );
    assert_eq!(int_var(&env, "t"), 6);
    assert!(env.get("i").is_none());
    assert!(env.get("j").is_none());

    // for-loop scope shadows an outer variable of the same name
    let env = must_run("i := 100; for (i := 0; i < 3; i++) { } x := i;");
    assert_eq!(int_var(&env, "x"), 100);

    // each iteration gets a fresh body scope: redeclaration is fine
    let env =
        must_run("n := 0; for (i := 0; i < 3; i++) { a := i; b := a + 1; n = n + b; } x := n;");
    assert_eq!(int_var(&env, "x"), 6);

    // ...but declaring the same name twice in one body fails
    let e = must_err("for (i := 0; i < 2; i++) { x := 1; x := 2; }");
    assert_eq!(e.0, "Variable 'x' already declared!; line 1");

    // the body sees the loop variable and the incremental update
    let env = must_run("s := 0; for (i := 0; i < 3; i++) { i = i + 0; s = s + i; } x := s;");
    assert_eq!(int_var(&env, "x"), 3);
}

#[test]
fn gen_and_loop_condition_shape() {
    fn run(inputs: i64) -> i64 {
        let (env, _) = run_with_args(
            "y := args.inputs/2; o := 0; \
             for (i := 0; i < args.inputs; i++) { \
               if ((i=y) & ((args.inputs&1)=0)) { o = 1; } \
               in_dx := -1; \
               if ((i&1)=1) in_dx = in_dx - 4; \
             } \
             res := o;",
            &[("inputs", Value::Int(inputs))],
        )
        .unwrap();
        assert!(env.get("in_dx").is_none());
        assert!(env.get("i").is_none());
        int_var(&env, "res")
    }
    assert_eq!(run(8), 1);
    assert_eq!(run(4), 1);
    assert_eq!(run(3), 0);
    assert_eq!(run(5), 0);
    assert_eq!(run(1), 0);
}

#[test]
fn while_loop_semantics() {
    let env = must_run("i := 0; s := 0; while (i < 4) { i = i + 1; s = s + i; } x := s;");
    assert_eq!(int_var(&env, "x"), 10);
    assert_eq!(int_var(&env, "i"), 4);

    // body has its own scope per iteration, condition is evaluated outside
    let env = must_run("i := 0; s := 0; while (i < 3) { k := i; s = s + k; i++; } x := s;");
    assert_eq!(int_var(&env, "x"), 3);
    assert!(env.get("k").is_none());

    // zero iterations
    let env = must_run("i := 9; s := 0; while (i < 3) { s = s + 1; } x := s;");
    assert_eq!(int_var(&env, "x"), 0);
}

#[test]
fn repeat_loop_semantics() {
    let env = must_run("i := 0; repeat { i++; } until (i >= 3); x := i;");
    assert_eq!(int_var(&env, "x"), 3);

    // do-while: body always runs at least once (cond already true)
    let env = must_run("i := 5; c := 0; repeat { c++; } until (i > 0); x := c;");
    assert_eq!(int_var(&env, "x"), 1);
    // repeat keeps going until the condition becomes true
    let env = must_run("i := 5; c := 0; repeat { c++; i = i - 2; } until (i < 0); x := c;");
    assert_eq!(int_var(&env, "x"), 3);

    // body scope is fresh and does not leak; condition sees outer variables
    let env = must_run("i := 0; repeat { t := i; i = t + 1; } until (i = 2); x := i; y := 1;");
    assert_eq!(int_var(&env, "x"), 2);
    assert!(env.get("t").is_none());
}

#[test]
fn export_declares_in_root_scope() {
    let env = must_run("if (true) { export z := 42; } out := z;");
    assert_eq!(int_var(&env, "z"), 42);
    assert_eq!(int_var(&env, "out"), 42);

    let env = must_run("for (i := 0; i < 1; i++) { export last := i + 7; } out := last;");
    assert_eq!(int_var(&env, "out"), 7);

    // export inside a plain block at top level
    let env = must_run("{ export top := 3; } out := top + 1;");
    assert_eq!(int_var(&env, "out"), 4);

    // redeclaring an exported variable is an error
    let e = must_err("if (true) { export z := 1; } if (true) { export z := 2; }");
    assert_eq!(e.0, "Variable 'z' already declared!; line 1");
    let e = must_err("export a := 1; a := 2;");
    assert_eq!(e.0, "Variable 'a' already declared!; line 1");

    // export does not hurt normal assignment afterwards
    let env = must_run("export a := 1; a = 2; x := a;");
    assert_eq!(int_var(&env, "x"), 2);

    // export cannot be combined with fields or other targets at runtime
    let e = must_err("m := {a: 1}; export m.a := 2;");
    assert_eq!(e.0, "export not allowed here!; line 1");
}

#[test]
fn export_in_loop_body_redeclaration_fails_on_second_iteration() {
    let e = must_err("for (i := 0; i < 3; i++) { export last := i; }");
    assert_eq!(e.0, "Variable 'last' already declared!; line 1");
}

#[test]
fn inc_and_dec_statements() {
    let env = must_run("i := 0; i++; i++; i--; x := i; j := 10; j--; j--; y := j;");
    assert_eq!(int_var(&env, "x"), 1);
    assert_eq!(int_var(&env, "y"), 8);

    let env = must_run("o := 0; for (i := 0; i < 3; i++) { o++; } x := o;");
    assert_eq!(int_var(&env, "x"), 3);

    // on a field of a map (read-modify-write through the reference)
    let env = must_run("m := {n: 1}; m.n++; m.n++; x := m.n;");
    assert_eq!(int_var(&env, "x"), 3);

    let e = must_err("i++;");
    assert_eq!(e.0, "Variable not found: i; line 1");
    let e = must_err(r#"s := "a"; s++;"#);
    assert_eq!(e.0, "not a number: a; line 1");
    // ++ is not valid inside an expression
    assert!(run_fresh("x := 1; y := x++;").is_err());
}

#[test]
fn functions_declare_call_and_recurse() {
    let env = must_run("func add(a, b) return a + b; x := add(1, 2);");
    assert_eq!(int_var(&env, "x"), 3);

    let env = must_run("func seven() return 7; x := seven();");
    assert_eq!(int_var(&env, "x"), 7);

    let env =
        must_run("func fact(n) { if (n <= 1) return 1; return n * fact(n - 1); } x := fact(5);");
    assert_eq!(int_var(&env, "x"), 120);

    // capturing an outer variable
    let env = must_run("base := 10; func plus(a) return a + base; x := plus(5);");
    assert_eq!(int_var(&env, "x"), 15);

    // nested functions capture the enclosing call frame
    let env =
        must_run("func outer(a) { func inner(b) return a + b; return inner(10); } x := outer(5);");
    assert_eq!(int_var(&env, "x"), 15);

    // functions are first-class values
    let env = must_run("func add(a, b) return a + b; g := add; x := g(2, 3);");
    assert_eq!(int_var(&env, "x"), 5);

    // anonymous functions
    let env = must_run("f := func(a) { return a * 2; }; x := f(21);");
    assert_eq!(int_var(&env, "x"), 42);

    // return unwinds out of loops in the function body
    let env = must_run(
        "func find(n) { for (i := 0; i < 10; i++) { if (i = n) return i; } return -1; } \
         a := find(3); b := find(20);",
    );
    assert_eq!(int_var(&env, "a"), 3);
    assert_eq!(int_var(&env, "b"), -1);

    let env = must_run(
        "func firstEven() { i := 0; while (true) { if ((i&1)=0) return i; i++; } } x := firstEven();",
    );
    assert_eq!(int_var(&env, "x"), 0);

    let env = must_run("func rep() { repeat { return 5; } until (true); } x := rep();");
    assert_eq!(int_var(&env, "x"), 5);

    // calling a function without return yields null: `:=` accepts it,
    // `=` reports "There is no value to assign!"
    let env = must_run("func nop() { x := 1; } r := nop();");
    assert_eq!(env.get("r"), Some(&Value::Null));
    let e = must_err("func nop() { x := 1; } r := 0; r = nop();");
    assert_eq!(e.0, "There is no value to assign!; line 1");

    let e = must_err("func f(a) return a; x := f();");
    assert_eq!(
        e.0,
        "wrong number of arguments! found: 0, expected: 1; line 1"
    );
    let e = must_err("func f(a) return a; x := f(1, 2);");
    assert_eq!(
        e.0,
        "wrong number of arguments! found: 2, expected: 1; line 1"
    );

    let e = must_err("func f(a, a) return a; x := f(1, 2);");
    assert_eq!(e.0, "Variable 'a' already declared!; line 1");

    let e = must_err("func f() return 1; f = 2;");
    assert_eq!(
        e.0,
        "Variable 'f' has wrong type. Needs to be InnerFunction, is Long; line 1"
    );
}

#[test]
fn return_outside_function_is_an_error() {
    let e = must_err("x := 1; return x;");
    assert_eq!(e.0, "The return statement is allowed only in a function!");
    let e = must_err("if (true) return 1;");
    assert_eq!(e.0, "The return statement is allowed only in a function!");
}

#[test]
fn args_fall_back_to_parent_args() {
    let mut host = MockHost::new();
    let parent = host.args(&[("bits", Value::Int(4)), ("inBits", Value::Int(2))]);
    let child = host.child_args(parent, &[("inBits", Value::Int(3))]);
    let mut env = env_with_args(child);
    let mut vm = Vm::new();
    vm.run("a := args.inBits; b := args.bits;", &mut env, &mut host)
        .unwrap();
    assert_eq!(int_var(&env, "a"), 3, "own key wins");
    assert_eq!(int_var(&env, "b"), 4, "falls back to parent args");

    // unknown keys in both layers are reported as missing struct values
    let e = vm
        .run("c := args.unknown;", &mut env, &mut host)
        .unwrap_err();
    assert_eq!(
        e.0,
        "Value 'unknown' is not available in the struct!; line 1"
    );

    // the fallback is evaluated at access time
    host.put(parent, "bits", Value::Int(9));
    vm.run("d := args.bits;", &mut env, &mut host).unwrap();
    assert_eq!(int_var(&env, "d"), 9);
}

#[test]
fn new_scope_does_not_leak_into_root_after_error_free_run() {
    // a loop that declares variables in the body and the for scope: after
    // the run the root env only contains the root declarations.
    let mut vm = Vm::new();
    let mut host = MockHost::new();
    let mut env = Env::new();
    let code = "r := 1; for (i := 0; i < 2; i++) { t := i; }";
    vm.run(code, &mut env, &mut host).unwrap();
    let names: Vec<&str> = env.vars.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(names, vec!["r"]);

    // cached parse result is reused on the same VM
    let mut env2 = Env::new();
    vm.run(code, &mut env2, &mut host).unwrap();
    assert_eq!(int_var(&env2, "r"), 1);
}
