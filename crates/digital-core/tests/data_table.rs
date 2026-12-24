use digital_core::ValueTable;
use digital_core::data::{ColumnInfo, DataValue, ValueFormat};
use digital_core::recorder::{Recorder, Sample, SignalSpec};
use digital_core::testing_executor::TableRow;

fn row(values: &[&str], description: &str) -> TableRow {
    TableRow {
        values: values.iter().map(|s| s.to_string()).collect(),
        description: description.to_string(),
    }
}

#[test]
fn display_matches_cli_verbose_protocol() {
    let mut table = ValueTable::new(vec!["A".into(), "Y".into()]);
    table.add(row(&["0", "0"], "L3"));
    table.add(row(&["1", "1"], "L4"));
    assert_eq!(table.to_string(), "A Y\n0 0\n1 1\n");
    assert_eq!(table.get_rows(), 2);
    assert_eq!(table.get_table_rows(), 2);
    assert_eq!(table.get_columns(), 2);
    assert_eq!(table.get_column_name(1), Some("Y"));
    assert_eq!(table.get_value(1, 0), Some("1"));
    assert_eq!(table.get_table_value(1, 1), Some("1"));
    assert_eq!(table.get_description(0), Some("L3"));
    assert_eq!(table.get_table_row(1).unwrap().description, "L4");
}

#[test]
fn omit_last_hides_only_the_table_view() {
    let mut table = ValueTable::new(vec!["A".into(), "Y".into()]);
    table.add(row(&["0", "0"], "L1"));
    table.add(row(&["1", "1"], "L2"));
    table.add(row(&["0", "1"], "L3"));
    table.omit_last();
    assert_eq!(table.get_rows(), 3);
    assert_eq!(table.get_table_rows(), 2);
    assert_eq!(table.to_string(), "A Y\n0 0\n1 1\n");
    assert_eq!(table.get_description(1), Some("L2"));
    assert_eq!(table.get_description(2), None);
    assert_eq!(table.get_table_value(2, 0), None);
    let visible: Vec<&str> = table.table_iter().map(|r| r.description.as_str()).collect();
    assert_eq!(visible, vec!["L1", "L2"]);
    // CSV iterates all raw rows like Java ValueTable.saveCSV.
    assert!(table.save_csv(None).contains("\"2\",\"0\",\"1\"\n"));
}

#[test]
fn max_size_drops_oldest_rows() {
    let mut table = ValueTable::new(vec!["A".into()]);
    table.set_max_size(3);
    for i in 0..5 {
        table.add(row(&[&i.to_string()], &format!("L{i}")));
    }
    assert_eq!(table.get_rows(), 3);
    assert_eq!(table.to_string(), "A\n2\n3\n4\n");
    assert_eq!(table.get_description(0), Some("L2"));
    assert_eq!(table.get_max(0), 4);

    let mut unlimited = ValueTable::new(vec!["A".into()]).with_max_size(0);
    for i in 0..10 {
        unlimited.add(row(&[&i.to_string()], ""));
    }
    assert_eq!(unlimited.get_rows(), 10);
}

#[test]
fn clear_resets_rows_and_max() {
    let mut table = ValueTable::new(vec!["A".into(), "B".into()]);
    table.add(row(&["0x10", "Z"], ""));
    assert_eq!(table.get_max(0), 0x10);
    table.clear();
    assert_eq!(table.get_rows(), 0);
    assert_eq!(table.get_table_rows(), 0);
    assert_eq!(table.get_max(0), 0);
    assert_eq!(table.to_string(), "A B\n");
}

#[test]
fn typed_rows_format_and_csv() {
    let mut table = ValueTable::new(vec!["A".into(), "B".into()]);
    table.add_values(&[DataValue::normal(0), DataValue::high_z()], "L1");
    table.add_values(&[DataValue::normal(0x1F), DataValue::dont_care()], "L2");
    table.add_values(&[DataValue::normal(5), DataValue::clock()], "L3");
    assert_eq!(table.to_string(), "A B\n0 Z\n1F X\n5 C\n");
    assert_eq!(table.get_data_value(1, 0), Some(DataValue::normal(0x1F)));
    assert_eq!(table.get_max(0), 0x1F);

    let csv = table.save_csv(None);
    assert_eq!(
        csv,
        "\"step\",\"A\",\"B\"\n\"0\",\"0\",\"Z\"\n\"1\",\"1F\",\"X\"\n\"2\",\"5\",\"C\"\n"
    );

    let info = [
        ColumnInfo::new(Some(ValueFormat::Dec), 8),
        ColumnInfo::new(Some(ValueFormat::Hex), 8),
    ];
    let csv = table.save_csv(Some(&info));
    assert_eq!(
        csv,
        "\"step\",\"A\",\"B\"\n\"0\",\"0\",\"Z\"\n\"1\",\"31\",\"X\"\n\"2\",\"5\",\"C\"\n"
    );

    let mut out = Vec::new();
    table.write_csv(&mut out, None).unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), table.save_csv(None));
}

#[test]
fn recorder_converts_to_value_table_like_java_observer() {
    let mut rec = Recorder::new(
        vec![SignalSpec::new("clk", 1), SignalSpec::new("bus", 8)],
        0,
    );
    rec.record(0, &[Sample::new(0, 0), Sample::new(0x0A, 0)]);
    rec.record(1, &[Sample::new(1, 0), Sample::new(0x0B, 0)]);
    rec.record(2, &[Sample::new(0, 0), Sample::new(0, 0xFF)]);
    let table = rec.to_value_table();
    assert_eq!(table.to_string(), "clk bus\n0 A\n1 B\n0 Z\n");
    assert_eq!(table.get_rows(), 3);
    assert_eq!(table.get_max(1), 0x0B);
    assert_eq!(
        table.save_csv(None),
        "\"step\",\"clk\",\"bus\"\n\"0\",\"0\",\"A\"\n\"1\",\"1\",\"B\"\n\"2\",\"0\",\"Z\"\n"
    );
}

#[test]
fn data_value_round_trip_through_table() {
    let mut table = ValueTable::new(vec!["A".into()]);
    table.add(row(&["AB"], ""));
    table.add(row(&["0x10"], ""));
    table.add(row(&["Z"], ""));
    assert_eq!(table.get_data_value(0, 0), Some(DataValue::normal(0xAB)));
    assert_eq!(table.get_data_value(1, 0), Some(DataValue::normal(0x10)));
    assert_eq!(table.get_data_value(2, 0), Some(DataValue::high_z()));
    assert_eq!(table.get_max(0), 0xAB);
}
