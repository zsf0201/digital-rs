mod common;

use common::*;
use digital_hgs::{Env, ObjRef, Value, Vm};

#[test]
fn this_attribute_read_and_write() {
    let mut host = MockHost::new();
    let args = host.args(&[
        ("bits", Value::Int(4)),
        ("inBits", Value::Int(2)),
        ("dataBits", Value::Int(8)),
        ("shift", Value::Int(3)),
    ]);
    let (mut env, this) = env_with_this(&mut host, args);
    let mut vm = Vm::new();
    vm.run(
        r#"this.Label = "G_" + args.bits;
           this.Bits = int(args.bits);
           this.Size = 3;
           this.Size++;
           x := this.Label;
           y := this.Size;"#,
        &mut env,
        &mut host,
    )
    .unwrap();
    assert_eq!(host.value(this, "Label"), Some(&Value::Str("G_4".into())));
    assert_eq!(host.value(this, "Bits"), Some(&Value::Int(4)));
    assert_eq!(host.value(this, "Size"), Some(&Value::Int(4)));
    assert_eq!(text_var(&env, "x"), "G_4");
    assert_eq!(int_var(&env, "y"), 4);
    assert!(
        host.sets.iter().any(|(o, k, _)| *o == this && k == "Label"),
        "'=' on a host object must go through obj_set"
    );
    assert!(host.declares.is_empty(), "'=' must not call obj_declare");

    // `:=` on an AllowSetAttributes-like object fails for existing keys
    let e = vm
        .run(r#"this.Label := "x";"#, &mut env, &mut host)
        .unwrap_err();
    assert_eq!(e.0, "Value 'Label' redeclared in struct!; line 1");
    // and '=' fails for unknown keys
    let e = vm
        .run("this.Unknown = 1;", &mut env, &mut host)
        .unwrap_err();
    assert_eq!(e.0, "Value 'Unknown' not declared in struct!; line 1");
}

#[test]
fn quoted_identifier_fields() {
    let mut host = MockHost::new();
    let args = host.args(&[
        ("inBits", Value::Int(2)),
        ("dataBits", Value::Int(10)),
        ("shift", Value::Int(4)),
    ]);
    let (mut env, this) = env_with_this(&mut host, args);
    let mut vm = Vm::new();
    vm.run(
        r#"this.'Input Splitting' = args.inBits + ",1";
           this.'Output Splitting' = "" + (args.inBits + 1);
           this.'Input Splitting' = args.shift + "," + (args.dataBits - args.shift);
           a := this.'Input Splitting';"#,
        &mut env,
        &mut host,
    )
    .unwrap();
    assert_eq!(
        host.value(this, "Input Splitting"),
        Some(&Value::Str("4,6".into()))
    );
    assert_eq!(
        host.value(this, "Output Splitting"),
        Some(&Value::Str("3".into()))
    );
    assert_eq!(text_var(&env, "a"), "4,6");
}

#[test]
fn host_functions_receive_evaluated_args_and_return_objects() {
    let mut host = MockHost::new();
    let args = host.args(&[]);
    let mut env = env_with_args(args);
    env.set("record", Value::HostFn(FN_RECORD));
    let mut vm = Vm::new();
    vm.run(
        r#"o := addComponent("LED", 2, 3);
           o.Color = 0x00ff00;
           o.rotation = 2;
           o.Label = "led";
           led := o;
           led.Size = 6;
           w := addWire(-1, 0, o.Size, 0);
           r := record(1 + 2, "a" + "b", 3 * 4);"#,
        &mut env,
        &mut host,
    )
    .unwrap();

    // addComponent returned a host object, which was then mutated
    assert_eq!(host.components.len(), 1);
    let (obj, name, x, y) = host.components[0].clone();
    assert_eq!(name, "LED");
    assert_eq!((x, y), (2, 3));
    assert_eq!(host.value(obj, "Color"), Some(&Value::Int(0x00ff00)));
    assert_eq!(host.value(obj, "rotation"), Some(&Value::Int(2)));
    assert_eq!(host.value(obj, "Label"), Some(&Value::Str("led".into())));
    assert_eq!(host.value(obj, "Size"), Some(&Value::Int(6)));
    assert_eq!(env.get("o"), Some(&Value::Obj(obj)));
    assert_eq!(env.get("led"), Some(&Value::Obj(obj)));

    // addWire received the evaluated field value o.Size
    assert_eq!(host.wires, vec![(-1, 0, 6, 0)]);
    // addWire returned null, declared into w
    assert_eq!(env.get("w"), Some(&Value::Null));

    // record got fully evaluated arguments and its return value was used
    assert_eq!(
        host.recorded,
        vec![vec![Value::Int(3), Value::Str("ab".into()), Value::Int(12),]]
    );
    assert_eq!(int_var(&env, "r"), 3);
}

#[test]
fn assigning_null_return_value_fails_like_java() {
    let mut host = MockHost::new();
    let args = host.args(&[]);
    let mut env = env_with_args(args);
    let mut vm = Vm::new();
    let e = vm
        .run("x = addWire(0, 0, 1, 1);", &mut env, &mut host)
        .unwrap_err();
    assert_eq!(e.0, "There is no value to assign!; line 1");
    assert_eq!(
        host.wires,
        vec![(0, 0, 1, 1)],
        "the right hand side is evaluated before the null check"
    );
}

#[test]
fn generic_component_args_support_declare_and_assign() {
    let mut host = MockHost::new();
    let args = host.args(&[]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(
        r#"s := addComponent("shift-inc.dig", 5, 0);
           s.shift := 1 << 2;
           s.label := "stage";
           s.shift = 8;"#,
        &mut env,
        &mut host,
    )
    .unwrap();
    let comp = host.components[0].0;
    assert_eq!(host.kind(comp), ObjKind::CompArgs);
    assert_eq!(host.value(comp, "shift"), Some(&Value::Int(8)));
    assert_eq!(host.value(comp, "label"), Some(&Value::Str("stage".into())));
    assert!(
        host.declares
            .iter()
            .any(|(o, k, v)| *o == comp && k == "shift" && *v == Value::Int(4)),
        "':=' must declare through obj_declare"
    );
    assert!(
        host.sets
            .iter()
            .any(|(o, k, v)| *o == comp && k == "shift" && *v == Value::Int(8)),
        "'=' on an existing value must go through obj_set"
    );
}

#[test]
fn generic_component_args_errors() {
    fn run_err(code: &str) -> (String, MockHost) {
        let mut host = MockHost::new();
        let args = host.args(&[]);
        let (mut env, _global) = env_for_custom(&mut host, args);
        let mut vm = Vm::new();
        let e = vm.run(code, &mut env, &mut host).unwrap_err();
        (e.0, host)
    }

    // '=' on an undeclared parameter fails before obj_set is called
    let (msg, host) = run_err(r#"s := addComponent("shift-inc.dig", 0, 0); s.undeclared = 5;"#);
    assert_eq!(msg, "Value 'undeclared' not declared in struct!; line 1");
    assert!(host.sets.is_empty());
    assert!(host.declares.is_empty());

    // reading an undeclared parameter is "not available"
    let (msg, _) = run_err(r#"s := addComponent("shift-inc.dig", 0, 0); x := s.nope;"#);
    assert_eq!(msg, "Value 'nope' is not available in the struct!; line 1");

    // declaring the same parameter twice fails
    let (msg, host) =
        run_err(r#"s := addComponent("shift-inc.dig", 0, 0); s.shift := 1; s.shift := 2;"#);
    assert_eq!(msg, "Value 'shift' redeclared in struct!; line 1");
    let comp = host.components[0].0;
    assert_eq!(host.value(comp, "shift"), Some(&Value::Int(1)));
}

#[test]
fn this_is_absent_for_custom_elements_and_setcircuit_for_others() {
    let mut host = MockHost::new();
    let args = host.args(&[]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    let e = vm
        .run(r#"this.Label = "x";"#, &mut env, &mut host)
        .unwrap_err();
    assert_eq!(e.0, "Variable not found: this; line 1");

    let args = host.args(&[]);
    let (mut env, _this) = env_with_this(&mut host, args);
    let e = vm
        .run(r#"setCircuit("x.dig");"#, &mut env, &mut host)
        .unwrap_err();
    assert_eq!(e.0, "Variable not found: setCircuit; line 1");
}

#[test]
fn global_object_declare_and_read() {
    let mut host = MockHost::new();
    let args = host.args(&[]);
    let (mut env, global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(
        "sh := 4; global.shift := sh; global.flag := true; a := global.shift; b := global.flag;",
        &mut env,
        &mut host,
    )
    .unwrap();
    assert_eq!(host.value(global, "shift"), Some(&Value::Int(4)));
    assert_eq!(host.value(global, "flag"), Some(&Value::Bool(true)));
    assert_eq!(int_var(&env, "a"), 4);
    assert!(bool_var(&env, "b"));

    // declaring an already existing global key is rejected
    let e = vm
        .run("global.shift := 9;", &mut env, &mut host)
        .unwrap_err();
    assert_eq!(e.0, "Value 'shift' redeclared in struct!; line 1");
    // ...and reading a missing one is reported
    let e = vm
        .run("x := global.missing;", &mut env, &mut host)
        .unwrap_err();
    assert_eq!(
        e.0,
        "Value 'missing' is not available in the struct!; line 1"
    );
}

#[test]
fn write_through_a_function_is_rejected() {
    let mut host = MockHost::new();
    let args = host.args(&[]);
    let mut env = env_with_args(args);
    let mut vm = Vm::new();
    for code in [
        "addWire(0, 0, 1, 1) = 1;",
        "addWire(0, 0, 1, 1) := 1;",
        "f := addWire; f = 1;", // assigning the variable is a type error
    ] {
        let e = vm.run(code, &mut env, &mut host).unwrap_err();
        assert!(
            e.0.contains("write to a function") || e.0.contains("wrong type"),
            "unexpected error for `{code}`: {e}"
        );
    }
    let e = vm
        .run("addWire(0, 0, 1, 1) := 1;", &mut env, &mut host)
        .unwrap_err();
    assert_eq!(e.0, "It's not possible to write to a function!; line 1");
}

#[test]
fn panic_builtin() {
    assert_eq!(must_err("panic();").0, "panic; line 1");
    assert_eq!(must_err(r#"panic("boom");"#).0, "boom; line 1");
    assert_eq!(
        must_err(r#"panic("err_notFound");"#).0,
        "err_notFound; line 1"
    );
    assert_eq!(
        must_err(r#"panic("err_badValue_N", 42);"#).0,
        "err_badValue_N; line 1",
        "err_ keys are handed back to the host layer"
    );
    assert_eq!(must_err(r#"panic("a" + "b" + 1);"#).0, "ab1; line 1");

    let e = must_err_with_args(
        r#"panic("only \"left\", \"right\" or \"arith\" is allowed as direction, not \"" + args.direction + "\"!");"#,
        &[("direction", Value::Str("up".into()))],
    );
    assert_eq!(
        e.0,
        "only \"left\", \"right\" or \"arith\" is allowed as direction, not \"up\"!; line 1"
    );

    // panic is an ordinary first-class builtin value
    assert_eq!(must_err(r#"f := panic; f("later");"#).0, "later; line 1");

    // execution stops at the panic
    let mut host = MockHost::new();
    let mut env = Env::new();
    let mut vm = Vm::new();
    let e = vm
        .run(
            r#"o := 0; if (true) { panic("stop"); } o = 1;"#,
            &mut env,
            &mut host,
        )
        .unwrap_err();
    assert_eq!(e.0, "stop; line 1");
    assert_eq!(int_var(&env, "o"), 0);
}

#[test]
fn host_errors_propagate() {
    let mut host = MockHost::new();
    let mut env = Env::new();
    env.set("bad", Value::HostFn(99));
    let mut vm = Vm::new();
    let e = vm.run("bad(1, 2);", &mut env, &mut host).unwrap_err();
    assert_eq!(e.0, "unknown host function 99; line 1");
}

#[test]
fn host_fn_value_can_be_copied_and_called() {
    let mut host = MockHost::new();
    let args = host.args(&[]);
    let mut env = env_with_args(args);
    env.set("record", Value::HostFn(FN_RECORD));
    let mut vm = Vm::new();
    vm.run(
        "r1 := record(1); g := record; r2 := g(2, 3);",
        &mut env,
        &mut host,
    )
    .unwrap();
    assert_eq!(int_var(&env, "r1"), 1);
    assert_eq!(int_var(&env, "r2"), 2);
    assert_eq!(host.recorded.len(), 2);
}

#[test]
fn exported_host_object_values_land_in_root_env() {
    let mut host = MockHost::new();
    let args = host.args(&[]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(
        r#"if (true) { export comp := addComponent("shift.dig", 1, 2); }"#,
        &mut env,
        &mut host,
    )
    .unwrap();
    let comp: ObjRef = host.components[0].0;
    assert_eq!(env.get("comp"), Some(&Value::Obj(comp)));
}
