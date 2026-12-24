//! SUP-14 timeout test. Kept in its own integration test binary so the
//! detached infinite-loop worker is terminated when the test process exits.

use digital_cli::run_cli_with_env;
use std::path::PathBuf;
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "digital_rs_cli_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn circuit(test_cases: &[(&str, &str)]) -> String {
    let mut tcs = String::new();
    for (label, data) in test_cases {
        let label_entry = if label.is_empty() {
            String::new()
        } else {
            format!("<entry><string>Label</string><string>{label}</string></entry>")
        };
        tcs.push_str(&format!(
            r#"<visualElement><elementName>Testcase</elementName><elementAttributes>{label_entry}<entry><string>Testdata</string><testData><dataString>{data}</dataString></testData></entry></elementAttributes><pos x="420" y="220"/></visualElement>"#
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes/>
  <visualElements>
    <visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="180" y="120"/></visualElement>
    <visualElement><elementName>Or</elementName><elementAttributes/><pos x="260" y="120"/></visualElement>
    <visualElement><elementName>NAnd</elementName><elementAttributes/><pos x="260" y="200"/></visualElement>
    <visualElement><elementName>And</elementName><elementAttributes/><pos x="400" y="160"/></visualElement>
    <visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>B</string></entry></elementAttributes><pos x="180" y="240"/></visualElement>
    <visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string>Y</string></entry></elementAttributes><pos x="520" y="180"/></visualElement>
    {tcs}
  </visualElements>
  <wires>
    <wire><p1 x="200" y="160"/><p2 x="240" y="200"/></wire>
    <wire><p1 x="200" y="200"/><p2 x="240" y="160"/></wire>
    <wire><p1 x="240" y="160"/><p2 x="260" y="160"/></wire>
    <wire><p1 x="360" y="160"/><p2 x="400" y="160"/></wire>
    <wire><p1 x="180" y="240"/><p2 x="200" y="240"/></wire>
    <wire><p1 x="200" y="240"/><p2 x="260" y="240"/></wire>
    <wire><p1 x="460" y="180"/><p2 x="520" y="180"/></wire>
    <wire><p1 x="180" y="120"/><p2 x="200" y="120"/></wire>
    <wire><p1 x="200" y="120"/><p2 x="260" y="120"/></wire>
    <wire><p1 x="360" y="200"/><p2 x="400" y="200"/></wire>
    <wire><p1 x="240" y="200"/><p2 x="260" y="200"/></wire>
    <wire><p1 x="340" y="220"/><p2 x="360" y="220"/></wire>
    <wire><p1 x="320" y="140"/><p2 x="360" y="140"/></wire>
    <wire><p1 x="200" y="120"/><p2 x="200" y="160"/></wire>
    <wire><p1 x="200" y="200"/><p2 x="200" y="240"/></wire>
    <wire><p1 x="360" y="200"/><p2 x="360" y="220"/></wire>
    <wire><p1 x="360" y="140"/><p2 x="360" y="160"/></wire>
  </wires>
</circuit>"#
    )
}

#[test]
fn timeout_reports_failure_and_continues() {
    let dir = temp_dir("timeout");
    let path = dir.join("slow.dig");
    let slow = "A B Y\n0 0 0\nwhile(1)\n0 0 0\nend while\n";
    let fast = "A B Y\n0 0 0\n0 1 1\n1 0 1\n1 1 0\n";
    std::fs::write(&path, circuit(&[("slow", slow), ("fast", fast)])).unwrap();
    let args: Vec<String> = vec![
        "test".into(),
        "-circ".into(),
        path.to_string_lossy().to_string(),
        "--timeout".into(),
        "0.2".into(),
        "--jobs".into(),
        "1".into(),
    ];
    let start = Instant::now();
    let (code, out) = run_cli_with_env(&args, None);
    let elapsed = start.elapsed();
    assert_eq!(code, 1, "{out}");
    assert!(elapsed.as_secs_f64() < 3.0, "elapsed {elapsed:?}");
    assert!(out.contains("slow: failed (timeout after 0.2s)\n"), "{out}");
    assert!(out.contains("fast: passed\n"), "{out}");
    assert!(out.ends_with("Tests have failed.\n"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}
