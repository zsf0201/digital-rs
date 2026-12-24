//! Smoke tests: parse and execute real `generic` code snippets taken from the
//! Digital v0.31 examples on a mock host.

mod common;

use common::*;
use digital_hgs::{ObjRef, Value, Vm};

/// `GrayCounter.dig`: `GrayFinal-inc.dig` element generic code.
const GRAY_FINAL_SWITCH: &str = r#"inBits:=2;
if (args.bits>3) {
  setCircuit("GrayNode-inc.dig");
}"#;

/// `GrayNode-inc.dig` / `GrayFinal-inc.dig`: recursive generic code.
const GRAY_NODE_EXPORT: &str = r#"export inBits := args.inBits+1;
if (args.inBits<args.bits-2) {
  setCircuit("GrayNode-inc.dig");
}"#;

/// `genAnd.dig` GenericCode.
const GEN_AND: &str = r#"y:=args.inputs/2;
out:=addComponent("Out",4,y);
out.Label="Y";
addWire(3,y,4,y);
o:=0;
for (i:=0;i<args.inputs;i++) {
   if ((i=y) & ((args.inputs&1)=0)) {
     o=1;
   }

   in_dx:=-1;
   if ((i&1)=1) in_dx=in_dx-4;

   in:=addComponent("In",in_dx,i+o);
   in.Label="in_"+i;
   addWire(in_dx,i+o,0,i+o);
}"#;

/// `genReg.dig` GenericCode.
const GEN_REG: &str = r#"for (i:=0;i<args.bits;i++) {
  y:=i*4;
  addComponent("Register",0,y);
  addWire(0,y,-3,y);
}
addWire(-1,-4,-1,args.bits*4-3);"#;

/// `barrelShifter2.dig` GenericCode (nested if/else, bitsNeededFor, loop,
/// `s.shift:=`, `global.shift:=`, `o.Bits=`, string comparisons).
const BARREL_SHIFTER_2: &str = r#"shiftCircuit:="";
if (args.direction="right") {
      shiftCircuit="shift-fixed-right-inc.dig";
} else {
      if (args.direction="arith") {
          shiftCircuit="shift-fixed-arith-right-inc.dig";
      } else {
          if (args.direction="left") {
              shiftCircuit="shift-fixed-left-inc.dig";
          } else {
              panic("only \"left\", \"right\" or \"arith\" is allowed as direction, not \""+args.direction+"\"!");
          }
      }
}

sh:=bitsNeededFor(args.dataBits)-1;
for (i:=0;i<sh;i++) {
    x:= i*5+2;
    s:=addComponent(shiftCircuit,x,0);
    s.shift:=1<<i;

    addWire(x+3,1,x+5,0);

    addWire(0,i+5,x-1,i+5);
    addWire(x-1,i+5,x-1,2);
    addWire(x-1,2,x,2);
}
global.shift:=sh;

o:=addComponent("Out",sh*5+2,0);
o.Bits=args.dataBits;
o.Label="Out";"#;

#[test]
fn gray_final_switch() {
    // args.bits = 4: renamed to GrayNode-inc.dig
    let mut host = MockHost::new();
    let args = host.args(&[("bits", Value::Int(4))]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(GRAY_FINAL_SWITCH, &mut env, &mut host).unwrap();
    assert_eq!(int_var(&env, "inBits"), 2);
    assert_eq!(host.set_circuit, vec!["GrayNode-inc.dig".to_string()]);
    assert!(env.get("this").is_none());

    // args.bits = 3: keeps the element name
    let mut host = MockHost::new();
    let args = host.args(&[("bits", Value::Int(3))]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(GRAY_FINAL_SWITCH, &mut env, &mut host).unwrap();
    assert_eq!(int_var(&env, "inBits"), 2);
    assert!(host.set_circuit.is_empty());

    // args.bits = 3 with extra whitespace/comment lines still parses
    let mut host = MockHost::new();
    let args = host.args(&[("bits", Value::Int(8))]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(
        "inBits:=2; // initial width\nif (args.bits>3) { setCircuit(\"GrayNode-inc.dig\"); }",
        &mut env,
        &mut host,
    )
    .unwrap();
    assert_eq!(host.set_circuit, vec!["GrayNode-inc.dig".to_string()]);
}

#[test]
fn gray_node_export_and_recursive_rename() {
    // args.inBits = 2, args.bits = 4: export 3, 2 < 2 is false
    let mut host = MockHost::new();
    let args = host.args(&[("inBits", Value::Int(2)), ("bits", Value::Int(4))]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(GRAY_NODE_EXPORT, &mut env, &mut host).unwrap();
    assert_eq!(int_var(&env, "inBits"), 3);
    assert!(host.set_circuit.is_empty());

    // args.inBits = 2, args.bits = 5: 2 < 3 is true -> rename
    let mut host = MockHost::new();
    let args = host.args(&[("inBits", Value::Int(2)), ("bits", Value::Int(5))]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(GRAY_NODE_EXPORT, &mut env, &mut host).unwrap();
    assert_eq!(int_var(&env, "inBits"), 3);
    assert_eq!(host.set_circuit, vec!["GrayNode-inc.dig".to_string()]);
}

#[test]
fn gen_reg_generic_code() {
    let mut host = MockHost::new();
    let args = host.args(&[("bits", Value::Int(3))]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(GEN_REG, &mut env, &mut host).unwrap();

    let comps: Vec<(String, i64, i64)> = host
        .components
        .iter()
        .map(|(_, n, x, y)| (n.clone(), *x, *y))
        .collect();
    assert_eq!(
        comps,
        vec![
            ("Register".to_string(), 0, 0),
            ("Register".to_string(), 0, 4),
            ("Register".to_string(), 0, 8),
        ]
    );
    assert_eq!(
        host.wires,
        vec![(0, 0, -3, 0), (0, 4, -3, 4), (0, 8, -3, 8), (-1, -4, -1, 9),]
    );
    assert!(env.get("i").is_none());
    assert!(env.get("y").is_none());

    // bits = 1: still one trailing wire
    let mut host = MockHost::new();
    let args = host.args(&[("bits", Value::Int(1))]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(GEN_REG, &mut env, &mut host).unwrap();
    assert_eq!(host.components.len(), 1);
    assert_eq!(host.wires, vec![(0, 0, -3, 0), (-1, -4, -1, 1)]);
}

#[test]
fn gen_and_loop_excerpt() {
    // the loop body from the task description, with `y` provided externally
    let code = r#"o:=0;
for (i:=0;i<args.inputs;i++) {
   if ((i=y) & ((args.inputs&1)=0)) {
     o=1;
   }

   in_dx:=-1;
   if ((i&1)=1) in_dx=in_dx-4;
}"#;
    let run = |inputs: i64, y: i64| -> (i64, bool, bool) {
        let mut host = MockHost::new();
        let args = host.args(&[("inputs", Value::Int(inputs))]);
        let mut env = env_with_args(args);
        env.set("y", Value::Int(y));
        let mut vm = Vm::new();
        vm.run(code, &mut env, &mut host).unwrap();
        (
            int_var(&env, "o"),
            env.get("i").is_none(),
            env.get("in_dx").is_none(),
        )
    };
    assert_eq!(run(8, 4), (1, true, true));
    assert_eq!(run(8, 2), (1, true, true));
    assert_eq!(run(3, 1), (0, true, true));
    assert_eq!(run(5, 2), (0, true, true));
}

#[test]
fn gen_and_full_generic_code_inputs_3() {
    let mut host = MockHost::new();
    let args = host.args(&[("inputs", Value::Int(3))]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(GEN_AND, &mut env, &mut host).unwrap();

    // §5.3: inputs=3 (odd) -> y = 1, o stays 0
    let comps: Vec<(String, i64, i64)> = host
        .components
        .iter()
        .map(|(_, n, x, y)| (n.clone(), *x, *y))
        .collect();
    assert_eq!(
        comps,
        vec![
            ("Out".to_string(), 4, 1),
            ("In".to_string(), -1, 0),
            ("In".to_string(), -5, 1),
            ("In".to_string(), -1, 2),
        ]
    );
    let out = host.components[0].0;
    assert_eq!(host.value(out, "Label"), Some(&Value::Str("Y".into())));
    let labels: Vec<Value> = host.components[1..]
        .iter()
        .map(|(o, _, _, _)| host.value(*o, "Label").cloned().unwrap())
        .collect();
    assert_eq!(
        labels,
        vec![
            Value::Str("in_0".into()),
            Value::Str("in_1".into()),
            Value::Str("in_2".into()),
        ]
    );
    assert_eq!(
        host.wires,
        vec![(3, 1, 4, 1), (-1, 0, 0, 0), (-5, 1, 0, 1), (-1, 2, 0, 2),]
    );
    assert_eq!(int_var(&env, "o"), 0);
    assert_eq!(int_var(&env, "y"), 1);
    assert!(env.get("i").is_none());
    assert!(env.get("in_dx").is_none());
    assert!(env.get("in").is_none());
}

#[test]
fn gen_and_full_generic_code_inputs_4() {
    let mut host = MockHost::new();
    let args = host.args(&[("inputs", Value::Int(4))]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(GEN_AND, &mut env, &mut host).unwrap();

    // inputs=4 (even): y = 2, o becomes 1 at i=2, later inputs shift down
    assert_eq!(int_var(&env, "y"), 2);
    assert_eq!(int_var(&env, "o"), 1);
    let comps: Vec<(String, i64, i64)> = host
        .components
        .iter()
        .map(|(_, n, x, y)| (n.clone(), *x, *y))
        .collect();
    assert_eq!(
        comps,
        vec![
            ("Out".to_string(), 4, 2),
            ("In".to_string(), -1, 0),
            ("In".to_string(), -5, 1),
            ("In".to_string(), -1, 3),
            ("In".to_string(), -5, 4),
        ]
    );
    assert_eq!(
        host.wires,
        vec![
            (3, 2, 4, 2),
            (-1, 0, 0, 0),
            (-5, 1, 0, 1),
            (-1, 3, 0, 3),
            (-5, 4, 0, 4),
        ]
    );
}

#[test]
fn barrel_shifter_2_generic_code_left_16() {
    let mut host = MockHost::new();
    let args = host.args(&[
        ("dataBits", Value::Int(16)),
        ("direction", Value::Str("left".into())),
    ]);
    let (mut env, global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(BARREL_SHIFTER_2, &mut env, &mut host).unwrap();

    // §5.1: 4 shift stages + Out, appended in call order
    assert_eq!(host.components.len(), 5);
    let expected_positions: [(i64, i64); 5] = [(2, 0), (7, 0), (12, 0), (17, 0), (22, 0)];
    for (idx, (x, y)) in expected_positions.iter().enumerate() {
        assert_eq!(
            (host.components[idx].2, host.components[idx].3),
            (*x, *y),
            "component #{idx}"
        );
    }
    for (idx, comp) in host.components[..4].iter().enumerate() {
        assert_eq!(comp.1, "shift-fixed-left-inc.dig", "component #{idx}");
    }
    assert_eq!(host.components[4].1, "Out");

    // generic parameters passed to the sub-circuits via `s.shift:=1<<i`
    for (idx, expected) in [1i64, 2, 4, 8].into_iter().enumerate() {
        let comp: ObjRef = host.components[idx].0;
        assert_eq!(host.kind(comp), ObjKind::CompArgs);
        assert_eq!(host.value(comp, "shift"), Some(&Value::Int(expected)));
    }
    let out = host.components[4].0;
    assert_eq!(host.value(out, "Bits"), Some(&Value::Int(16)));
    assert_eq!(host.value(out, "Label"), Some(&Value::Str("Out".into())));

    // 16 wires in call order (§5.1)
    let expected_wires: Vec<(i64, i64, i64, i64)> = vec![
        (5, 1, 7, 0),
        (0, 5, 1, 5),
        (1, 5, 1, 2),
        (1, 2, 2, 2),
        (10, 1, 12, 0),
        (0, 6, 6, 6),
        (6, 6, 6, 2),
        (6, 2, 7, 2),
        (15, 1, 17, 0),
        (0, 7, 11, 7),
        (11, 7, 11, 2),
        (11, 2, 12, 2),
        (20, 1, 22, 0),
        (0, 8, 16, 8),
        (16, 8, 16, 2),
        (16, 2, 17, 2),
    ];
    assert_eq!(host.wires, expected_wires);

    assert_eq!(host.value(global, "shift"), Some(&Value::Int(4)));
    assert_eq!(int_var(&env, "sh"), 4);
    assert_eq!(text_var(&env, "shiftCircuit"), "shift-fixed-left-inc.dig");
    assert_eq!(env.get("o"), Some(&Value::Obj(out)));
    assert!(env.get("i").is_none());
    assert!(env.get("x").is_none());
    assert!(env.get("s").is_none());
    assert!(host.set_circuit.is_empty());
}

#[test]
fn barrel_shifter_2_direction_branches() {
    // direction="right" selects the right shifter
    let mut host = MockHost::new();
    let args = host.args(&[
        ("dataBits", Value::Int(3)),
        ("direction", Value::Str("right".into())),
    ]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(BARREL_SHIFTER_2, &mut env, &mut host).unwrap();
    // bitsNeededFor(3)-1 = 2-1 = 1 stage
    assert_eq!(host.components.len(), 2);
    assert_eq!(host.components[0].1, "shift-fixed-right-inc.dig");
    assert_eq!(host.components[1].1, "Out");
    assert_eq!((host.components[1].2, host.components[1].3), (5 + 2, 0));
    let out = host.components[1].0;
    assert_eq!(host.value(out, "Bits"), Some(&Value::Int(3)));
    assert_eq!(
        env.get("shiftCircuit"),
        Some(&Value::Str("shift-fixed-right-inc.dig".into()))
    );

    // direction="arith"
    let mut host = MockHost::new();
    let args = host.args(&[
        ("dataBits", Value::Int(2)),
        ("direction", Value::Str("arith".into())),
    ]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(BARREL_SHIFTER_2, &mut env, &mut host).unwrap();
    assert_eq!(host.components[0].1, "shift-fixed-arith-right-inc.dig");

    // anything else panics with the exact message
    let mut host = MockHost::new();
    let args = host.args(&[
        ("dataBits", Value::Int(8)),
        ("direction", Value::Str("up".into())),
    ]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    let e = vm.run(BARREL_SHIFTER_2, &mut env, &mut host).unwrap_err();
    assert_eq!(
        e.0,
        "only \"left\", \"right\" or \"arith\" is allowed as direction, not \"up\"!; line 11"
    );
    assert!(host.components.is_empty());
}

#[test]
fn barrel_shifter_shift_inc_generic_code() {
    // shift-inc.dig: `shift := 1<<(args.shiftBits-1); setCircuit(args.circuit);`
    let mut host = MockHost::new();
    let args = host.args(&[
        ("shiftBits", Value::Int(4)),
        ("circuit", Value::Str("shift-fixed-left-inc.dig".into())),
    ]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(
        "shift := 1<<(args.shiftBits-1); setCircuit(args.circuit);",
        &mut env,
        &mut host,
    )
    .unwrap();
    assert_eq!(int_var(&env, "shift"), 8);
    assert_eq!(
        host.set_circuit,
        vec!["shift-fixed-left-inc.dig".to_string()]
    );

    // recursive variant
    let code = r#"if (args.shiftBits=2) {
  export shift := 1;
  setCircuit(args.circuit);
} else {
  export shiftBits := args.shiftBits-1;
}"#;
    let mut host = MockHost::new();
    let args = host.args(&[
        ("shiftBits", Value::Int(2)),
        ("circuit", Value::Str("shift-fixed-left-inc.dig".into())),
    ]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(code, &mut env, &mut host).unwrap();
    assert_eq!(int_var(&env, "shift"), 1);
    assert_eq!(
        host.set_circuit,
        vec!["shift-fixed-left-inc.dig".to_string()]
    );

    let mut host = MockHost::new();
    let args = host.args(&[
        ("shiftBits", Value::Int(5)),
        ("circuit", Value::Str("shift-fixed-left-inc.dig".into())),
    ]);
    let (mut env, _global) = env_for_custom(&mut host, args);
    let mut vm = Vm::new();
    vm.run(code, &mut env, &mut host).unwrap();
    assert_eq!(int_var(&env, "shiftBits"), 4);
    assert!(env.get("shift").is_none());
    assert!(host.set_circuit.is_empty());
}

#[test]
fn conway_style_code_with_comments_colors_and_quoted_fields() {
    let mut host = MockHost::new();
    let args = host.args(&[
        ("size", Value::Int(10)),
        ("shift", Value::Int(4)),
        ("dataBits", Value::Int(16)),
    ]);
    let (mut env, this) = env_with_this(&mut host, args);
    let code = r#"// generic conway cell
size := args.size;
led := addComponent("LED", 0, 0);
led.Color = 0x00ff00;
led.Size = size - 3;
led.rotation = 2;
t := addComponent("Tunnel", 1, 1);
t.rotation = 2;
t.NetName = "n_" + size;
t.rotation = 2; // set again
cell := addComponent("genCell.dig", 2, 2);
cell.default := random(2);
cell.index := 1 << 3;
this.'Input Splitting' = args.shift + "," + (args.dataBits - args.shift);
"#;
    let mut vm = Vm::new();
    vm.run(code, &mut env, &mut host).unwrap();

    let led = host.components[0].0;
    assert_eq!(host.value(led, "Color"), Some(&Value::Int(0x00ff00)));
    assert_eq!(host.value(led, "Size"), Some(&Value::Int(7)));
    assert_eq!(host.value(led, "rotation"), Some(&Value::Int(2)));

    let tunnel = host.components[1].0;
    assert_eq!(host.value(tunnel, "rotation"), Some(&Value::Int(2)));
    assert_eq!(
        host.value(tunnel, "NetName"),
        Some(&Value::Str("n_10".into()))
    );

    let cell = host.components[2].0;
    assert_eq!(host.kind(cell), ObjKind::CompArgs);
    match host.value(cell, "default") {
        Some(Value::Int(v)) => assert!((0..2).contains(v)),
        other => panic!("expected random(2) result, got {other:?}"),
    }
    assert_eq!(host.value(cell, "index"), Some(&Value::Int(8)));

    assert_eq!(
        host.value(this, "Input Splitting"),
        Some(&Value::Str("4,12".into()))
    );
    assert_eq!(int_var(&env, "size"), 10);
    assert!(env.get("led").is_some());
}

#[test]
fn string_escapes_and_comments() {
    let env = must_run(r#"x := "a\\b\nc\td\"e"; // trailing comment"#);
    assert_eq!(text_var(&env, "x"), "a\\b\nc\td\"e");

    // comment-only / empty code is a valid (empty) program
    let env = must_run("// nothing to do here\n");
    assert!(env.vars.is_empty());
    let env = must_run("   \n\t\r\n");
    assert!(env.vars.is_empty());

    // '//' inside a string is not a comment
    let env = must_run(r#"u := "http://example.com"; // comment"#);
    assert_eq!(text_var(&env, "u"), "http://example.com");
}

#[test]
fn exported_variables_survive_across_runs_of_the_same_vm() {
    // generic code from an element is executed once per element on a shared
    // Vm: the parsed program cache must be reusable with a fresh Env.
    let mut vm = Vm::new();
    let mut host = MockHost::new();
    let code = GRAY_NODE_EXPORT;
    for (bits, renamed) in [(4, false), (5, true), (3, false)] {
        let args = host.args(&[("inBits", Value::Int(2)), ("bits", Value::Int(bits))]);
        let (mut env, _global) = env_for_custom(&mut host, args);
        host.set_circuit.clear();
        vm.run(code, &mut env, &mut host).unwrap();
        assert_eq!(int_var(&env, "inBits"), 3);
        assert_eq!(!host.set_circuit.is_empty(), renamed, "bits={bits}");
    }

    // and the cached program is used when the same code string is run again
    let mut env = digital_hgs::Env::new();
    vm.run(GRAY_NODE_EXPORT, &mut env, &mut host).unwrap_err();
}
