use digital_analysis::builder::circuit::CircuitBuilder;
use digital_analysis::expression::Expression;
use digital_analysis::{SpeedTest, Statistics};
use digital_components::create_model_with_library;
use digital_formats::{DigFile, Library};
use std::path::PathBuf;

fn analyze_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/resources/analyze")
}

fn load_model(name: &str) -> digital_core::model::Model {
    let dir = analyze_dir();
    let file = DigFile::read(&dir.join(name)).unwrap();
    let library = Library::scan(&dir);
    create_model_with_library(&file.circuit(), &library).unwrap()
}

#[test]
fn statistics_rows_and_csv() {
    let mut builder = CircuitBuilder::new();
    let a = Expression::variable("a");
    let b = Expression::variable("b");
    let y = Expression::and([a.clone(), b.clone()]).unwrap();
    builder.add_combinatorial("y", y).unwrap();
    let circuit = builder.create_circuit().unwrap();
    let model = create_model_with_library(&circuit, &Library::empty()).unwrap();
    let stats = Statistics::new(&model);
    let rows = stats.rows();
    assert!(rows.iter().any(|r| r.name == "And" && r.count == 1));
    let csv = stats.to_csv();
    assert!(csv.starts_with("Component,Inputs,Bits,Addr. Bits,Number\n"));
    assert!(csv.contains("And,2,1,,1\n"));
}

#[test]
fn statistics_sequential_model() {
    let model = load_model("analyzeTestDFF.dig");
    let stats = Statistics::new(&model);
    let rows = stats.rows();
    assert!(rows.iter().any(|r| r.name == "FlipflopD" && r.count == 2));
    assert!(rows.iter().any(|r| r.name == "And"));
    let csv = stats.to_csv();
    assert!(csv.contains("FlipflopD,,1,,2\n"));
}

#[test]
fn speed_test_no_clock() {
    let mut model = load_model("analyzeTest.dig");
    let mut st = SpeedTest::new(&mut model);
    let err = st.calculate_for(10, 10).unwrap_err();
    assert_eq!("No clock found in logic", err.message);
}

#[test]
fn speed_test_with_clock() {
    let mut model = load_model("analyzeTestDFF.dig");
    let mut st = SpeedTest::new(&mut model);
    let result = st.calculate_for(20, 100).unwrap();
    assert!(result.cycles > 0);
    assert!(result.time_seconds > 0.0);
    assert!(result.frequency > 0.0);
    assert_eq!(result.cycles % 50, 0);
}
