use digital_analysis::builder::circuit::{
    BuilderOptions, CircuitBuilder, build_circuit_from_truth_table, circuit_to_dig_xml,
    sequential_var_name,
};
use digital_analysis::expression::Expression;
use digital_analysis::{TruthTable, analyse_truth_table};
use digital_formats::{CircuitData, DigFile, Library};

fn parse_circuit(circuit: &CircuitData) -> CircuitData {
    let xml = circuit_to_dig_xml(circuit);
    DigFile::parse(&xml, None).unwrap().circuit()
}

fn analyse_built(circuit: &CircuitData) -> TruthTable {
    let parsed = parse_circuit(circuit);
    analyse_truth_table(&parsed, &Library::empty()).unwrap()
}

fn var(name: &str) -> Expression {
    Expression::variable(name)
}

fn and(es: Vec<Expression>) -> Expression {
    Expression::and(es).unwrap()
}

fn or(es: Vec<Expression>) -> Expression {
    Expression::or(es).unwrap()
}

fn not(e: Expression) -> Expression {
    Expression::not(e)
}

fn check_table(tt: &TruthTable, name: &str, expected: &[u8]) {
    let t = tt
        .get_result_by_name(name)
        .unwrap_or_else(|| panic!("result {name} not found"));
    assert_eq!(expected.len(), t.size(), "wrong size for {name}");
    for (i, e) in expected.iter().enumerate() {
        assert_eq!(*e, t.get(i).as_int(), "wrong value at {i} for {name}");
    }
}

#[test]
fn builder_combinatorial_xor() {
    let a = var("a");
    let b = var("b");
    let y = and(vec![or(vec![a.clone(), b.clone()]), not(and(vec![a, b]))]);
    let mut builder = CircuitBuilder::new();
    builder.add_combinatorial("y", y).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    assert_eq!(vec!["a", "b"], tt.get_var_names());
    check_table(&tt, "y", &[0, 1, 1, 0]);
}

#[test]
fn builder_combinatorial_nand_only() {
    let a = var("a");
    let b = var("b");
    let y = and(vec![a.clone(), b.clone()]);
    let mut builder = CircuitBuilder::new();
    builder.set_use_nand_only(true);
    builder.add_combinatorial("y", y).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    check_table(&tt, "y", &[0, 0, 0, 1]);
}

#[test]
fn builder_combinatorial_nor_only() {
    let a = var("a");
    let b = var("b");
    let y = or(vec![a.clone(), b.clone()]);
    let mut builder = CircuitBuilder::new();
    builder.set_use_nor_only(true);
    builder.add_combinatorial("y", y).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    check_table(&tt, "y", &[0, 1, 1, 1]);
}

#[test]
fn builder_nand_only_xor() {
    let a = var("a");
    let b = var("b");
    let y = and(vec![or(vec![a.clone(), b.clone()]), not(and(vec![a, b]))]);
    let mut builder = CircuitBuilder::new();
    builder.set_use_nand_only(true);
    builder.add_combinatorial("y", y).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    check_table(&tt, "y", &[0, 1, 1, 0]);
}

#[test]
fn builder_nor_only_xor() {
    let a = var("a");
    let b = var("b");
    let y = and(vec![or(vec![a.clone(), b.clone()]), not(and(vec![a, b]))]);
    let mut builder = CircuitBuilder::new();
    builder.set_use_nor_only(true);
    builder.add_combinatorial("y", y).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    check_table(&tt, "y", &[0, 1, 1, 0]);
}

#[test]
fn builder_nand_two_tree() {
    let a = var("a");
    let b = var("b");
    let c = var("c");
    let y = and(vec![a, b, c]);
    let mut modifier_n = digital_analysis::NInputs::new(2);
    let mut modifier_nand = digital_analysis::NAnd;
    let y = digital_analysis::modify_expression_all(y, &mut [&mut modifier_n, &mut modifier_nand]);
    let mut builder = CircuitBuilder::new();
    builder.add_combinatorial("y", y).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    check_table(&tt, "y", &[0, 0, 0, 0, 0, 0, 0, 1]);
}

#[test]
fn builder_lut() {
    let a = var("a");
    let b = var("b");
    let c = var("c");
    let y = or(vec![and(vec![a.clone(), b.clone()]), c.clone()]);
    let mut builder = CircuitBuilder::new();
    builder.set_use_luts(true);
    builder.add_combinatorial("y", y).unwrap();
    let circuit = builder.create_circuit().unwrap();
    assert!(
        circuit
            .elements
            .iter()
            .any(|e| e.element_name == "LookUpTable")
    );
    let tt = analyse_built(&circuit);
    // vars sorted a,b,c; row index bits: a is MSB, c is LSB
    check_table(&tt, "y", &[0, 1, 0, 1, 0, 1, 1, 1]);
}

#[test]
fn builder_sequential_counter() {
    let y0 = var("Y_0");
    let y1 = var("Y_1");
    let y0s = not(y0.clone());
    let y1s = or(vec![
        and(vec![not(y0.clone()), y1.clone()]),
        and(vec![y0.clone(), not(y1.clone())]),
    ]);
    let mut builder = CircuitBuilder::new();
    builder.add_sequential("Y_0", y0s).unwrap();
    builder.add_sequential("Y_1", y1s).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    assert_eq!(vec!["Y_0^n", "Y_1^n"], tt.get_var_names());
    check_table(&tt, "Y_0^{n+1}", &[1, 1, 0, 0]);
    check_table(&tt, "Y_1^{n+1}", &[0, 1, 1, 0]);
}

#[test]
fn builder_sequential_jk() {
    let y0 = var("Y_0");
    let y1 = var("Y_1");
    let y0s = not(y0.clone());
    let y1s = or(vec![
        and(vec![not(y0.clone()), y1.clone()]),
        and(vec![y0.clone(), not(y1.clone())]),
    ]);
    let mut builder = CircuitBuilder::new();
    builder.set_use_jk(true);
    builder.add_sequential("Y_0", y0s).unwrap();
    builder.add_sequential("Y_1", y1s).unwrap();
    let circuit = builder.create_circuit().unwrap();
    assert!(circuit.elements.iter().any(|e| e.element_name == "JK_FF"));
    let tt = analyse_built(&circuit);
    check_table(&tt, "Y_0^{n+1}", &[1, 1, 0, 0]);
    check_table(&tt, "Y_1^{n+1}", &[0, 1, 1, 0]);
}

#[test]
fn builder_sequential_jk_not_equal() {
    let y0 = var("Y_0");
    let y1 = var("Y_1");
    let y0s = not(y0.clone());
    let y1s = or(vec![not(y0.clone()), not(y1.clone())]);
    let mut builder = CircuitBuilder::new();
    builder.set_use_jk(true);
    builder.add_sequential("Y_0", y0s).unwrap();
    builder.add_sequential("Y_1", y1s).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    check_table(&tt, "Y_0^{n+1}", &[1, 1, 0, 0]);
    check_table(&tt, "Y_1^{n+1}", &[1, 1, 1, 0]);
}

#[test]
fn builder_local_vars() {
    let a = var("a");
    let b = var("b");
    let c = var("c");
    let d = var("d");
    let a1 = or(vec![a.clone(), b.clone()]);
    let a2 = or(vec![c.clone(), d.clone()]);
    let y = Expression::xor(var("a1"), var("a2"));
    let mut builder = CircuitBuilder::new();
    builder.set_resolve_local_vars(true);
    builder.add_combinatorial("a1", a1).unwrap();
    builder.add_combinatorial("a2", a2).unwrap();
    builder.add_combinatorial("y", y).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let outs: Vec<String> = circuit
        .elements
        .iter()
        .filter(|e| e.element_name == "Out")
        .map(|e| e.attributes.label())
        .collect();
    assert_eq!(vec!["y".to_string()], outs);
    let tt = analyse_built(&circuit);
    assert_eq!(vec!["a", "b", "c", "d"], tt.get_var_names());
    let mut expected = Vec::new();
    for i in 0..16 {
        let a = (i >> 3) & 1;
        let b = (i >> 2) & 1;
        let c = (i >> 1) & 1;
        let d = i & 1;
        expected.push(((a | b) ^ (c | d)) as u8);
    }
    check_table(&tt, "y", &expected);
}

#[test]
fn builder_sequential_constant() {
    let mut builder = CircuitBuilder::new();
    builder.add_sequential("Y_0", Expression::one()).unwrap();
    builder.add_sequential("Y_1", Expression::zero()).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    assert_eq!(vec!["Y_0^n"], tt.get_var_names());
    check_table(&tt, "Y_0^{n+1}", &[1, 1]);
    check_table(&tt, "Y_1", &[0, 0]);
}

#[test]
fn builder_round_trip_truth_table() {
    let mut tt = TruthTable::with_vars(vec!["a".to_string(), "b".to_string()]);
    tt.add_result_with_values(
        "y".to_string(),
        digital_analysis::BoolTable::from_string("0110"),
    );
    let circuit = build_circuit_from_truth_table(&tt, &BuilderOptions::default()).unwrap();
    let analysed = analyse_built(&circuit);
    check_table(&analysed, "y", &[0, 1, 1, 0]);
}

#[test]
fn builder_buses() {
    let mut info = digital_analysis::ModelAnalyserInfo::new(None, false);
    info.add_input_bus("A", vec!["A_0".to_string(), "A_1".to_string()]);
    info.add_output_bus("B", vec!["B_0".to_string(), "B_1".to_string()]);
    info.set_in_out(
        vec![
            ("A_0".to_string(), Some("i1".to_string())),
            ("A_1".to_string(), Some("i2".to_string())),
        ],
        vec![
            ("B_0".to_string(), Some("o1".to_string())),
            ("B_1".to_string(), Some("o2".to_string())),
        ],
    );
    let mut builder = CircuitBuilder::new();
    builder.set_model_analyzer_info(info);
    builder.add_combinatorial("B_0", var("A_0")).unwrap();
    builder.add_combinatorial("B_1", var("A_1")).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let ins: Vec<_> = circuit
        .elements
        .iter()
        .filter(|e| e.element_name == "In")
        .collect();
    assert_eq!(1, ins.len());
    assert_eq!("A", ins[0].attributes.label());
    assert_eq!(2, ins[0].attributes.int_or("Bits", 0));
    assert_eq!("i1,i2", ins[0].attributes.string("pinNumber"));
    let outs: Vec<_> = circuit
        .elements
        .iter()
        .filter(|e| e.element_name == "Out")
        .collect();
    assert_eq!(1, outs.len());
    assert_eq!("B", outs[0].attributes.label());
    assert_eq!(2, outs[0].attributes.int_or("Bits", 0));
    assert_eq!("o1,o2", outs[0].attributes.string("pinNumber"));
    let mut tt = analyse_built(&circuit);
    assert_eq!(vec!["A_1", "A_0"], tt.get_var_names());
    check_table(&tt, "B_0", &[0, 1, 0, 1]);
    check_table(&tt, "B_1", &[0, 0, 1, 1]);
    let p = tt.model_analyzer_info_mut().unwrap().pins();
    assert_eq!(Some(&"i1".to_string()), p.get("A_0"));
    assert_eq!(Some(&"i2".to_string()), p.get("A_1"));
    assert_eq!(Some(&"o1".to_string()), p.get("B_0"));
    assert_eq!(Some(&"o2".to_string()), p.get("B_1"));
}

#[test]
fn builder_state_probe() {
    let mut info = digital_analysis::ModelAnalyserInfo::new(None, false);
    info.set_state_signal_name(Some("S".to_string()));
    info.set_state_signal_bit_names(vec!["a".to_string(), "b".to_string()]);
    let mut builder = CircuitBuilder::new();
    builder.set_model_analyzer_info(info);
    builder
        .add_combinatorial("y", and(vec![var("a"), var("b")]))
        .unwrap();
    let circuit = builder.create_circuit().unwrap();
    let probes: Vec<_> = circuit
        .elements
        .iter()
        .filter(|e| e.element_name == "Probe")
        .collect();
    assert_eq!(1, probes.len());
    assert_eq!("S", probes[0].attributes.label());
    assert_eq!(2, probes[0].attributes.int_or("Bits", 0));
    let tt = analyse_built(&circuit);
    check_table(&tt, "y", &[0, 0, 0, 1]);
}

#[test]
fn builder_expanded_table_non_contiguous() {
    let a = var("a");
    let b = var("b");
    let c = var("c");
    let d = var("d");
    let e = var("e");
    let f = var("f");
    let g = var("g");
    let h = var("h");
    let mut builder = CircuitBuilder::new();
    builder
        .add_combinatorial("y", or(vec![a.clone(), c.clone(), d.clone()]))
        .unwrap();
    for (name, v) in [("ub", b), ("ue", e), ("uf", f), ("ug", g), ("uh", h)] {
        builder.add_combinatorial(name, v).unwrap();
    }
    let circuit = builder.create_circuit().unwrap();
    let tt = analyse_built(&circuit);
    assert_eq!(
        vec!["a", "b", "c", "d", "e", "f", "g", "h"],
        tt.get_var_names()
    );
    let y = tt.get_result_by_name("y").unwrap();
    assert!(y.is_expanded());
    assert_eq!(vec!["a", "c", "d"], y.expanded_vars().unwrap());
    for i in 0..256usize {
        let a = (i >> 7) & 1;
        let c = (i >> 5) & 1;
        let d = (i >> 4) & 1;
        let expected = (a | c | d) as u8;
        assert_eq!(expected, y.get(i).as_int(), "row {i}");
    }
}

#[test]
fn sequential_var_name_test() {
    assert_eq!(Some("Y_0n".to_string()), sequential_var_name("Y_0n+1"));
    assert_eq!(Some("Y_0^n".to_string()), sequential_var_name("Y_0^{n+1}"));
    assert_eq!(None, sequential_var_name("Y_0"));
}
