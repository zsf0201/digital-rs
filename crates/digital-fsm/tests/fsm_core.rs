use std::path::PathBuf;

use digital_fsm::{
    Fsm, Optimizer, State, Transition, fac, get_time_complexity, load_fsm, minimize_first,
};

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("fsm")
        .join(name)
}

fn minimized(tt: &digital_fsm::TruthTable, index: usize) -> String {
    minimize_first(&tt.vars, tt.result(index))
        .unwrap()
        .to_string()
}

#[test]
fn transition_table_blink_and_blink_on_off() {
    let mut fsm = Fsm::new();
    let a = fsm.add_state(State::new("a"));
    let b = fsm.add_state(State::new("b"));
    fsm.add_transition_opt(a, b, None).unwrap();
    fsm.add_transition_opt(b, a, None).unwrap();
    let tt = fsm.create_truth_table(None).unwrap();
    assert_eq!(tt.rows(), 2);
    assert_eq!(tt.result_count(), 1);
    assert_eq!(minimized(&tt, 0), "not(Z_0^n)");

    let mut fsm = Fsm::new();
    let a = fsm.add_state(State::new("a"));
    let b = fsm.add_state(State::new("b"));
    fsm.add_transition(a, b, "Run").unwrap();
    fsm.add_transition(b, a, "Run").unwrap();
    let tt = fsm.create_truth_table(None).unwrap();
    assert_eq!(tt.rows(), 4);
    assert_eq!(tt.result_count(), 1);
    assert_eq!(
        minimized(&tt, 0),
        "or(and(Run,not(Z_0^n)),and(not(Run),Z_0^n))"
    );
}

#[test]
fn transition_table_outputs_and_mealy() {
    let mut fsm = Fsm::new();
    let a = fsm.add_state(State::new("a").with_values("y=0"));
    let b = fsm.add_state(State::new("b").with_values("y=1"));
    fsm.add_transition_opt(a, b, None).unwrap();
    fsm.add_transition_opt(b, a, None).unwrap();
    let tt = fsm.create_truth_table(None).unwrap();
    assert_eq!(tt.rows(), 2);
    assert_eq!(tt.result_count(), 2);
    assert_eq!(minimized(&tt, 0), "not(Z_0^n)");
    assert_eq!(minimized(&tt, 1), "Z_0^n");

    let mut fsm = Fsm::new();
    let a = fsm.add_state(State::new("a").with_number(0));
    let b = fsm.add_state(State::new("b").with_number(1));
    let t = fsm.add_transition(a, b, "R").unwrap();
    fsm.transitions[t].values = "Y=1".to_string();
    fsm.add_transition(b, a, "").unwrap();
    let tt = fsm.create_truth_table(None).unwrap();
    assert_eq!(tt.rows(), 4);
    assert_eq!(tt.result_count(), 2);
    assert_eq!(minimized(&tt, 0), "and(R,not(Z_0^n))");
    assert_eq!(minimized(&tt, 1), "and(R,not(Z_0^n))");
}

#[test]
fn transition_table_errors() {
    // non-deterministic
    let mut fsm = Fsm::new();
    let a = fsm.add_state(State::new("a"));
    let b = fsm.add_state(State::new("b"));
    let c = fsm.add_state(State::new("c"));
    fsm.add_transition(a, b, "Run").unwrap();
    fsm.add_transition(a, c, "Run").unwrap();
    assert!(fsm.create_truth_table(None).is_err());

    // duplicate state number
    let mut fsm = Fsm::new();
    let a = fsm.add_state(State::new("a"));
    let b = fsm.add_state(State::new("b").with_number(1));
    let c = fsm.add_state(State::new("c").with_number(1));
    fsm.add_transition(a, b, "Run").unwrap();
    fsm.add_transition(b, c, "Run").unwrap();
    assert!(fsm.create_truth_table(None).is_err());

    // no initial state
    let mut fsm = Fsm::new();
    let a = fsm.add_state(State::new("a").with_number(1));
    let b = fsm.add_state(State::new("b").with_number(2));
    fsm.add_transition(a, b, "Run").unwrap();
    fsm.clear_initial();
    assert!(fsm.create_truth_table(None).is_err());
}

#[test]
fn counter10_truth_table_matches_java() {
    let fsm = load_fsm(data("counter10.fsm")).unwrap();
    let tt = fsm.create_truth_table(None).unwrap();
    assert_eq!(
        tt.vars,
        vec!["Z_3^n", "Z_2^n", "Z_1^n", "Z_0^n", "clr", "en"]
    );
    // 4 next-state bits + D0..D3 (from D=0000..1001) + ov
    assert_eq!(tt.result_count(), 9);
    assert_eq!(tt.result_name(0), "Z_3^{n+1}");
    assert_eq!(tt.result_name(4), "D0");
    assert_eq!(tt.result_name(8), "ov");
    assert_eq!(
        minimized(&tt, 0),
        "or(and(Z_0^n,Z_1^n,Z_2^n,not(clr),en),and(not(Z_0^n),Z_3^n,not(clr)),and(Z_3^n,not(clr),not(en)))"
    );
}

#[test]
fn optimizer_matches_java_expectations() {
    let fsm = load_fsm(data("stepperSimple.fsm")).unwrap();
    assert_eq!(get_time_complexity(&fsm), 24);
    let mut opt = Optimizer::new(&fsm).unwrap();
    assert_eq!(opt.initial_complexity(), 28);
    opt.optimize_fsm().unwrap();
    assert_eq!(opt.best_complexity(), 12);
    opt.apply_best();
    let numbers: Vec<i32> = opt.fsm().states.iter().map(|s| s.number).collect();
    assert_eq!(numbers, vec![0, 1, 3, 2]);

    let fsm = load_fsm(data("trafficLightBlink.fsm")).unwrap();
    assert_eq!(get_time_complexity(&fsm), 6720);
    let mut opt = Optimizer::new(&fsm).unwrap();
    assert_eq!(opt.initial_complexity(), 14);
    opt.optimize_fsm().unwrap();
    assert_eq!(opt.best_complexity(), 9);

    assert_eq!(fac(20), 2432902008176640000);
    assert_eq!(fac(21), i64::MAX);
}

#[test]
fn svg_export_matches_java_layout() {
    let fsm = load_fsm(data("trafficLightMoore.fsm")).unwrap();
    let svg = fsm.to_svg();
    assert!(svg.contains("<!-- Created with Digital by H.Neemann -->"));
    assert!(svg.contains("width=\"75.6mm\""));
    assert!(svg.contains("height=\"75.6mm\""));
    assert!(svg.contains("viewBox=\"348 108 504 504\""));
    assert!(svg.contains("<circle"));
    assert!(svg.contains("<text"));
    assert!(svg.ends_with("</svg>"));
}

#[test]
fn transition_values_are_kept() {
    let t = Transition::new(0, 1, "R").with_values("Y=1");
    assert_eq!(t.values, "Y=1");
    assert_eq!(t.condition, "R");
}
