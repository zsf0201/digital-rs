use std::fs;
use std::path::PathBuf;

use digital_fsm::{Fsm, load_fsm, parse_fsm};

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("fsm")
}

fn sample_files() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(data_dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("fsm"))
        .collect();
    files.sort();
    files
}

/// Inserts `<defaultDC>false</defaultDC>` after each `<initialAngle>` line,
/// which is what current Digital versions write on save.
fn with_default_dc(xml: &str) -> String {
    let mut out = String::new();
    for line in xml.split_inclusive('\n') {
        out.push_str(line);
        if line.trim_start().starts_with("<initialAngle>") {
            out.push_str("      <defaultDC>false</defaultDC>\n");
        }
    }
    out
}

#[test]
fn all_samples_roundtrip_semantically_and_idempotently() {
    let files = sample_files();
    assert_eq!(files.len(), 9, "expected 9 sample fsm files");
    for path in files {
        let original = fs::read_to_string(&path).unwrap();
        let fsm = parse_fsm(&original).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let written = fsm.to_xml();
        let reparsed = parse_fsm(&written).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        assert_eq!(fsm, reparsed, "semantic mismatch for {path:?}");
        assert_eq!(written, reparsed.to_xml(), "not idempotent for {path:?}");
    }
}

#[test]
fn serialized_samples_match_java_output() {
    let files = sample_files();
    for path in files {
        let original = fs::read_to_string(&path).unwrap();
        let fsm = load_fsm(&path).unwrap();
        let expected = with_default_dc(&original);
        let actual = fsm.to_xml();
        if actual != expected {
            let mut diff_line = None;
            for (i, (a, b)) in actual.lines().zip(expected.lines()).enumerate() {
                if a != b {
                    diff_line = Some((i + 1, a.to_string(), b.to_string()));
                    break;
                }
            }
            panic!(
                "XML mismatch for {path:?}: actual lines={} expected lines={} first diff={diff_line:?}",
                actual.lines().count(),
                expected.lines().count()
            );
        }
    }
}

#[test]
fn empty_fsm_serializes_like_java() {
    let fsm = Fsm::new();
    assert_eq!(
        fsm.to_xml(),
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<fsm>\n  <states/>\n  <transitions/>\n</fsm>"
    );
}
