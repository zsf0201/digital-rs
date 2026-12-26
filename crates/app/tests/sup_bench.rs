//! SUP-03/07/08/09 headless verification:
//! - 10,000-edit undo/redo timing (SUP-03);
//! - clipboard copy -> XML -> parse -> paste round-trips and 20+ malicious /
//!   random XML inputs without panics (SUP-09);
//! - 20+ corrupt config samples recover with a visible error (SUP-08);
//! - child writer processes for `scripts/sup_kill_test.py` (SUP-07/08).

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use digital_core::attrs::AttrValue;
use digital_formats::DigFile;
use digital_rs::document::{ClipboardFragment, SchematicDocument};
use digital_ui::Language;
use digital_ui::config::{AppConfig, ThemeChoice, load_from_with_report, save_to};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "digital-rs-sup-{tag}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn median(mut values: Vec<Duration>) -> Duration {
    values.sort();
    values[values.len() / 2]
}

fn p95(values: &[Duration]) -> Duration {
    let mut sorted = values.to_vec();
    sorted.sort();
    let idx = (sorted.len() * 95 / 100).min(sorted.len().saturating_sub(1));
    sorted[idx]
}

fn max(values: &[Duration]) -> Duration {
    values.iter().copied().max().unwrap_or_default()
}

// ---------------------------------------------------------------------------
// SUP-03: undo/redo with 10,000 history entries
// ---------------------------------------------------------------------------

fn history_doc(elements: usize) -> SchematicDocument {
    let mut doc = SchematicDocument::new_empty();
    for i in 0..elements {
        doc.add_element("And", ((i as i64) * 40, 0), &[]);
    }
    for i in 0..elements.saturating_sub(1) {
        doc.add_wire(((i as i64) * 40, 0), ((i as i64 + 1) * 40, 0));
    }
    doc
}

#[test]
fn undo_redo_after_10k_history_under_16ms() {
    const ELEMENTS: usize = 32;
    const EDITS: usize = 10_000;
    let mut doc = history_doc(ELEMENTS);
    let edit_start = Instant::now();
    for i in 0..EDITS {
        let idx = i % ELEMENTS;
        doc.set_element_attribute(idx, "Label", AttrValue::Text(format!("G{i}")))
            .unwrap();
    }
    let edit_elapsed = edit_start.elapsed();
    assert!(doc.can_undo());
    let xml_before_undo = doc.to_xml();

    let mut undo_times = Vec::new();
    let mut undone = 0usize;
    while doc.can_undo() {
        let t = Instant::now();
        assert!(doc.undo());
        undo_times.push(t.elapsed());
        undone += 1;
        assert!(undone <= 1000, "undo stack is not bounded");
    }
    assert_eq!(undone, 200, "MAX_UNDO_DEPTH should retain 200 snapshots");
    let xml_after_undo = doc.to_xml();
    assert_ne!(xml_after_undo, xml_before_undo);

    let mut redo_times = Vec::new();
    let mut redone = 0usize;
    while doc.can_redo() {
        let t = Instant::now();
        assert!(doc.redo());
        redo_times.push(t.elapsed());
        redone += 1;
        assert!(redone <= 1000, "redo stack is not bounded");
    }
    assert_eq!(redone, 200);
    assert_eq!(doc.to_xml(), xml_before_undo);

    let undo_median = median(undo_times.clone());
    let undo_p95 = p95(&undo_times);
    let undo_max = max(&undo_times);
    let redo_median = median(redo_times.clone());
    let redo_p95 = p95(&redo_times);
    let redo_max = max(&redo_times);
    eprintln!(
        "SUP-03: {EDITS} edits on {ELEMENTS}-element doc in {:.1} ms; undo median {:.3} / p95 {:.3} / max {:.3} ms; redo median {:.3} / p95 {:.3} / max {:.3} ms",
        edit_elapsed.as_secs_f64() * 1000.0,
        undo_median.as_secs_f64() * 1000.0,
        undo_p95.as_secs_f64() * 1000.0,
        undo_max.as_secs_f64() * 1000.0,
        redo_median.as_secs_f64() * 1000.0,
        redo_p95.as_secs_f64() * 1000.0,
        redo_max.as_secs_f64() * 1000.0,
    );
    assert!(
        undo_p95 <= Duration::from_millis(16),
        "undo p95 {undo_p95:?} exceeds 16 ms (max {undo_max:?})"
    );
    assert!(
        redo_p95 <= Duration::from_millis(16),
        "redo p95 {redo_p95:?} exceeds 16 ms (max {redo_max:?})"
    );
    assert!(
        undo_max <= Duration::from_millis(16),
        "single undo {undo_max:?} exceeds 16 ms"
    );
    assert!(
        redo_max <= Duration::from_millis(16),
        "single redo {redo_max:?} exceeds 16 ms"
    );
}

#[test]
fn undo_redo_on_large_document_budget() {
    // 2,000 elements is closer to a real medium/large schematic than the
    // 128-element history benchmark above.
    const ELEMENTS: usize = 2_000;
    let mut doc = SchematicDocument::from_xml(&large_doc_xml("L", ELEMENTS)).unwrap();
    for i in 0..50 {
        doc.set_element_attribute(i, "Label", AttrValue::Text(format!("L{i}")))
            .unwrap();
    }
    let mut times = Vec::new();
    for _ in 0..50 {
        let t = Instant::now();
        assert!(doc.undo());
        times.push(t.elapsed());
    }
    let mut redo_times = Vec::new();
    for _ in 0..50 {
        let t = Instant::now();
        assert!(doc.redo());
        redo_times.push(t.elapsed());
    }
    let undo_p95 = p95(&times);
    let redo_p95 = p95(&redo_times);
    eprintln!(
        "SUP-03 large doc ({ELEMENTS} elements): undo p95 {:.3} / max {:.3} ms; redo p95 {:.3} / max {:.3} ms",
        undo_p95.as_secs_f64() * 1000.0,
        max(&times).as_secs_f64() * 1000.0,
        redo_p95.as_secs_f64() * 1000.0,
        max(&redo_times).as_secs_f64() * 1000.0,
    );
    // The 16 ms acceptance target is defined for history depth (10k edits),
    // which the test above verifies. A 2,000-element document additionally
    // pays a full XML re-parse on each undo; debug builds are allowed a
    // relaxed ceiling and the measured value is recorded for release re-test.
    let ceiling = if cfg!(debug_assertions) {
        Duration::from_millis(300)
    } else {
        Duration::from_millis(16)
    };
    assert!(
        undo_p95 <= ceiling,
        "large-doc undo p95 {undo_p95:?} exceeds {ceiling:?}"
    );
    assert!(
        redo_p95 <= ceiling,
        "large-doc redo p95 {redo_p95:?} exceeds {ceiling:?}"
    );
}

// ---------------------------------------------------------------------------
// SUP-09: clipboard round-trip and hostile XML
// ---------------------------------------------------------------------------

const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit customRootAttr="keepme">
  <version>1</version>
  <attributes>
    <entry><string>shapeType</string><shapeType>CUSTOM</shapeType></entry>
  </attributes>
  <visualElements>
    <visualElement>
      <elementName>And</elementName>
      <elementAttributes>
        <entry><string>Label</string><string>G1</string></entry>
        <entry><string>Bits</string><int>4</int></entry>
        <entry><string>unknownAttr</string><unknownType a="b"><inner>xyz</inner></unknownType></entry>
      </elementAttributes>
      <pos x="600" y="240"/>
    </visualElement>
    <visualElement>
      <elementName>Not</elementName>
      <elementAttributes>
        <entry><string>rotation</string><rotation rotation="3"/></entry>
      </elementAttributes>
      <pos x="800" y="240"/>
    </visualElement>
  </visualElements>
  <wires>
    <wire><p1 x="600" y="240"/><p2 x="800" y="240"/></wire>
    <wire><p1 x="800" y="240"/><p2 x="900" y="240"/></wire>
  </wires>
  <customExtension foo="bar"><payload>preserve &amp; me</payload></customExtension>
</circuit>"#;

/// Test-local stand-in for the clipboard XML parser: parses a full `.dig`
/// circuit XML and extracts all elements plus their internal wires.
///
/// `ClipboardFragment` currently has no `from_xml`/`to_xml` methods in
/// `document.rs`; the app stores fragments in memory and uses
/// `SchematicDocument::from_xml` for external XML. This helper exercises the
/// exact same parser path for the hostile-input tests.
fn fragment_from_xml(xml: &str) -> Result<ClipboardFragment, String> {
    let doc = SchematicDocument::from_xml(xml)?;
    let indices: Vec<usize> = (0..doc.circuit().elements.len()).collect();
    Ok(doc.copy_selection(&indices))
}

#[test]
fn clipboard_roundtrip_three_way() {
    // Rust -> XML -> Rust: copy selection, serialize through a carrier
    // document, parse back, compare the fragment.
    let doc = SchematicDocument::from_xml(SAMPLE).unwrap();
    let frag = doc.copy_selection(&[0, 1]);
    assert_eq!(frag.elements.len(), 2);
    assert_eq!(frag.wires.len(), 1, "only the internal wire is copied");
    assert_eq!(frag.wires[0].p1, (600, 240));
    assert_eq!(frag.wires[0].p2, (800, 240));

    let mut carrier = SchematicDocument::new_empty();
    let pasted = carrier.paste(&frag, (0, 0));
    assert_eq!(pasted, vec![0, 1]);
    let xml = carrier.to_xml();
    let dig = DigFile::parse(&xml, None).expect("clipboard XML must be valid .dig");
    assert_eq!(dig.circuit().elements.len(), 2);
    assert_eq!(dig.circuit().wires.len(), 1);

    let frag2 = fragment_from_xml(&xml).expect("clipboard XML must parse");
    assert_eq!(frag2, frag, "fragment must survive XML round-trip");

    // XML -> Rust -> paste: paste the parsed fragment into a target document
    // with an existing element, translated by an offset.
    let mut target = SchematicDocument::new_empty();
    target.add_element("In", (0, 0), &[]);
    let xml_before = target.to_xml();
    let new_idx = target.paste(&frag2, (100, 200));
    assert_eq!(new_idx, vec![1, 2]);
    assert_eq!(target.circuit().elements[1].pos, (700, 440));
    assert_eq!(target.circuit().elements[2].pos, (900, 440));
    assert_eq!(target.circuit().elements[1].element_name, "And");
    assert_eq!(
        target.circuit().elements[1].attributes.string("Label"),
        "G1"
    );
    assert_eq!(target.circuit().elements[1].attributes.string("Bits"), "4");
    assert!(
        target.circuit().elements[1]
            .attributes
            .get("unknownAttr")
            .is_some()
    );
    assert_eq!(target.circuit().elements[2].element_name, "Not");
    assert_eq!(
        target.circuit().elements[2]
            .attributes
            .get("rotation")
            .and_then(|v| v.attr("rotation")),
        Some("3")
    );
    assert_eq!(target.circuit().wires.len(), 1);
    assert_eq!(target.circuit().wires[0].p1, (700, 440));
    assert_eq!(target.circuit().wires[0].p2, (900, 440));
    // Paste is a single undo step.
    assert!(target.undo());
    assert_eq!(target.to_xml(), xml_before);
    assert!(target.redo());
    assert_eq!(target.circuit().elements.len(), 3);

    // Re-serialize the target and parse it again: the pasted content is
    // stable across another XML generation.
    let target_xml = target.to_xml();
    let reparsed = SchematicDocument::from_xml(&target_xml).unwrap();
    assert_eq!(reparsed.circuit().elements.len(), 3);
    assert_eq!(reparsed.circuit().wires.len(), 1);
    assert_eq!(
        reparsed.circuit().elements[1].attributes,
        target.circuit().elements[1].attributes
    );

    // Original Digital -> Rust: a real v0.31 `.dig` file (when the reference
    // corpus is present) must survive copy -> paste -> XML -> parse.
    let full_adder =
        Path::new("D:/digital-ref/Digital-v0.31/Digital/examples/combinatorial/FullAdder.dig");
    if full_adder.is_file() {
        let original = fs::read_to_string(full_adder).unwrap();
        let source = SchematicDocument::from_xml(&original).unwrap();
        let all: Vec<usize> = (0..source.circuit().elements.len()).collect();
        let frag = source.copy_selection(&all);
        assert!(!frag.elements.is_empty());
        let mut carrier = SchematicDocument::new_empty();
        carrier.paste(&frag, (0, 0));
        let xml = carrier.to_xml();
        let reparsed = SchematicDocument::from_xml(&xml).unwrap();
        assert_eq!(
            reparsed.circuit().elements.len(),
            source.circuit().elements.len()
        );
        for (a, b) in source
            .circuit()
            .elements
            .iter()
            .zip(&reparsed.circuit().elements)
        {
            assert_eq!(a.element_name, b.element_name);
            assert_eq!(a.attributes, b.attributes);
            assert_eq!(a.pos, b.pos);
        }
        let frag2 = fragment_from_xml(&xml).unwrap();
        assert_eq!(frag2, frag);
    }
}

fn malicious_xml_cases() -> Vec<(&'static str, String)> {
    let mut cases: Vec<(&'static str, String)> = Vec::new();
    cases.push(("empty", String::new()));
    cases.push((
        "truncated",
        "<?xml version=\"1.0\"?><circuit><version>1".to_string(),
    ));
    cases.push((
        "mismatched_tags",
        "<circuit><version>1</version><visualElements></circuit>".to_string(),
    ));
    cases.push((
        "deep_nesting_500",
        format!("{}{}", "<a>".repeat(500), "</a>".repeat(500)),
    ));
    cases.push((
        "deep_nesting_10000",
        format!("{}{}", "<a>".repeat(10_000), "</a>".repeat(10_000)),
    ));
    cases.push((
        "deep_circuit_nesting",
        format!(
            "<circuit><version>1</version>{}{}</circuit>",
            "<a>".repeat(1000),
            "</a>".repeat(1000)
        ),
    ));
    let huge = "A".repeat(1_000_000);
    cases.push((
        "huge_attribute",
        format!(
            "<circuit><version>1</version><visualElements><visualElement><elementName>And</elementName><elementAttributes><entry><string>Label</string><string>{huge}</string></entry></elementAttributes><pos x=\"0\" y=\"0\"/></visualElement></visualElements><wires/></circuit>"
        ),
    ));
    let mut duplicates = String::from("<circuit><version>1</version><visualElements>");
    for i in 0..1000 {
        duplicates.push_str(&format!(
            "<visualElement><elementName>And</elementName><elementAttributes><entry><string>Label</string><string>D{i}</string></entry></elementAttributes><pos x=\"{i}\" y=\"0\"/></visualElement>"
        ));
    }
    duplicates.push_str("</visualElements><wires/></circuit>");
    cases.push(("duplicate_elements", duplicates));
    cases.push((
        "duplicate_attributes",
        "<circuit><version>1</version><visualElements><visualElement><elementName>And</elementName><elementAttributes/><pos x=\"1\" x=\"2\" y=\"3\"/></visualElement></visualElements><wires/></circuit>".to_string(),
    ));
    cases.push((
        "nul_and_control_chars",
        "<circuit><version>1</version><attributes><entry><string>Label</string><string>a\0b\u{1}\u{7f}c</string></entry></attributes><visualElements/><wires/></circuit>".to_string(),
    ));
    cases.push((
        "bad_entities",
        "<circuit><version>1</version><attributes><entry><string>L</string><string>&bogus; &#x110000; &#0; &amp;</string></entry></attributes><visualElements/><wires/></circuit>".to_string(),
    ));
    cases.push((
        "xxe_doctype",
        "<!DOCTYPE foo [<!ENTITY xxe SYSTEM \"file:///C:/Windows/win.ini\">]><circuit><version>1</version><attributes><entry><string>L</string><string>&xxe;</string></entry></attributes><visualElements/><wires/></circuit>".to_string(),
    ));
    cases.push((
        "billion_laughs",
        "<!DOCTYPE lolz [<!ENTITY lol \"lol\"><!ENTITY lol2 \"&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;\">]><circuit><version>1</version><attributes><entry><string>L</string><string>&lol2;</string></entry></attributes><visualElements/><wires/></circuit>".to_string(),
    ));
    cases.push(("wrong_root", "<foo><bar/></foo>".to_string()));
    cases.push(("missing_children", "<circuit/>".to_string()));
    cases.push((
        "bad_pos_numbers",
        "<circuit><version>1</version><visualElements><visualElement><elementName>And</elementName><elementAttributes/><pos x=\"notanumber\" y=\"999999999999999999999999999\"/></visualElement></visualElements><wires/></circuit>".to_string(),
    ));
    cases.push((
        "empty_element_name",
        "<circuit><version>1</version><visualElements><visualElement><elementName></elementName><elementAttributes/><pos x=\"0\" y=\"0\"/></visualElement></visualElements><wires/></circuit>".to_string(),
    ));
    cases.push((
        "malformed_wire",
        "<circuit><version>1</version><visualElements/><wires><wire><p1 x=\"1\"/></wire></wires></circuit>".to_string(),
    ));
    cases.push((
        "weird_reference",
        "<circuit><version>1</version><visualElements><visualElement><elementName>And</elementName><elementAttributes><entry><string>rotation</string><rotation reference=\"../../../../nope\"/></entry></elementAttributes><pos x=\"0\" y=\"0\"/></visualElement></visualElements><wires/></circuit>".to_string(),
    ));
    cases.push((
        "cdata_and_comments",
        "<circuit><version>1</version><!-- c --><visualElements><visualElement><elementName><![CDATA[And]]></elementName><elementAttributes/><pos x=\"0\" y=\"0\"/></visualElement></visualElements><wires/></circuit>".to_string(),
    ));
    cases.push(("bom_valid", format!("\u{feff}{SAMPLE}")));
    cases.push(("trailing_content", format!("{SAMPLE}<extra/>")));
    cases
}

#[test]
fn malicious_and_random_xml_never_panics() {
    let mut cases = malicious_xml_cases();
    assert!(cases.len() >= 20, "expected at least 20 hostile cases");

    // Deterministic random text (including XML metacharacters and controls).
    let alphabet: Vec<char> = "<>&\"'/=;:!?[]{}()#% \t\n\r\0\u{1}\u{7f}abcXYZ0123中文"
        .chars()
        .collect();
    let mut state = 0x1234_5678_9ABC_DEF0u64;
    for i in 0..100 {
        let mut len_state = state;
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let len = (len_state % 200) as usize;
        let mut s = String::new();
        for _ in 0..len {
            len_state = len_state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            s.push(alphabet[(len_state as usize) % alphabet.len()]);
        }
        cases.push((Box::leak(format!("random_{i}").into_boxed_str()), s));
    }

    for (name, text) in &cases {
        let result = catch_unwind(AssertUnwindSafe(|| {
            let doc = SchematicDocument::from_xml(text);
            let frag = fragment_from_xml(text);
            if let Ok(doc) = &doc {
                let _ = doc.to_xml();
                let _ = doc.circuit().elements.len();
            }
            if let Ok(frag) = &frag {
                let mut carrier = SchematicDocument::new_empty();
                let _ = carrier.paste(frag, (10, 20));
                let _ = carrier.to_xml();
            }
        }));
        assert!(result.is_ok(), "case {name} panicked");
    }

    // Invalid UTF-8 on disk must return Err from `open`, never panic.
    let dir = TempDir::new("bad-utf8");
    let path = dir.path().join("bad.dig");
    fs::write(&path, [0xff, 0xfe, 0x00, 0x7b]).unwrap();
    let result = catch_unwind(AssertUnwindSafe(|| SchematicDocument::open(&path)));
    assert!(result.is_ok(), "invalid UTF-8 file panicked");
    assert!(result.unwrap().is_err());
}

// ---------------------------------------------------------------------------
// SUP-08: 20+ corrupt config samples
// ---------------------------------------------------------------------------

fn corrupt_config_samples() -> Vec<(&'static str, Vec<u8>)> {
    let mut cases: Vec<(&'static str, Vec<u8>)> = Vec::new();
    let mut push = |name: &'static str, text: &str| cases.push((name, text.as_bytes().to_vec()));
    push("empty", "");
    push("open_brace", "{");
    push("truncated_key", "{\"theme\":");
    push("bad_theme", "{\"theme\":\"no_such_theme\"}");
    push("bad_language", "{\"language\":123}");
    push("bad_bool", "{\"show_grid\":\"yes\"}");
    push("bad_recent_type", "{\"recent_files\":\"nope\"}");
    push("bad_recent_items", "{\"recent_files\":[1,2,3]}");
    push("null_root", "null");
    push("array_root", "[]");
    push("string_root", "\"just a string\"");
    push("number_root", "12345");
    push("missing_value", "{\"theme\":\"inkline\",\"show_grid\":}");
    push("bom_invalid", "\u{feff}{");
    push("huge_number", "{\"show_grid\":1e9999}");
    push(
        "deep_json",
        &format!(
            "{}{}",
            "{\"a\":".repeat(200),
            "1".to_string() + &"}".repeat(200)
        ),
    );
    push(
        "duplicate_keys",
        "{\"theme\":\"inkline\",\"theme\":\"graphite\"}",
    );
    push("trailing_garbage", "{\"theme\":\"inkline\"} garbage");
    push("comments", "// comment\n{\"theme\":\"inkline\"}");
    push("null_theme", "{\"theme\":null}");
    push("bool_root", "true");
    push("bad_escape", "{\"theme\":\"ink\\qline\"}");
    cases.push(("invalid_utf8", vec![0xff, 0xfe, 0x00, 0x7b]));
    cases.push(("truncated_utf8", vec![0x7b, 0x22, 0xc3]));
    cases
}

#[test]
fn corrupt_config_samples_do_not_panic_and_report() {
    let cases = corrupt_config_samples();
    assert!(cases.len() >= 20, "expected at least 20 corrupt samples");
    let dir = TempDir::new("config-corrupt");
    let path = dir.path().join("config.json");
    let backup = path.with_extension("json.corrupt");
    let mut recovered = 0usize;
    let mut read_errors = 0usize;
    for (name, bytes) in &cases {
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(&backup);
        fs::write(&path, bytes).unwrap();
        let result = catch_unwind(AssertUnwindSafe(|| load_from_with_report(&path)));
        let (cfg, report) = match result {
            Ok(v) => v,
            Err(_) => panic!("corrupt config sample {name} panicked"),
        };
        assert_eq!(cfg, AppConfig::default(), "sample {name}");
        assert!(report.defaulted, "sample {name} must fall back to defaults");
        assert!(
            report.error.as_deref().is_some_and(|e| !e.is_empty()),
            "sample {name} must expose a visible error"
        );
        if report.recovered {
            recovered += 1;
            let backup_path = report
                .corrupt_backup
                .clone()
                .unwrap_or_else(|| panic!("sample {name} missing backup path"));
            assert!(backup_path.exists(), "sample {name} backup missing");
            assert_eq!(
                fs::read(&backup_path).unwrap(),
                *bytes,
                "sample {name} backup content changed"
            );
            assert!(!path.exists(), "sample {name} corrupt file should be moved");
        } else {
            read_errors += 1;
            assert!(
                path.exists(),
                "sample {name} read error should leave the file in place"
            );
        }
    }
    eprintln!(
        "SUP-08 corrupt config samples: {} total, {recovered} parse-recovered with backup, {read_errors} read errors reported",
        cases.len()
    );
    assert!(recovered >= 20, "expected >= 20 parse-recovered samples");
}

// ---------------------------------------------------------------------------
// SUP-07/08: child writer processes for scripts/sup_kill_test.py
// ---------------------------------------------------------------------------

fn large_doc_xml(tag: &str, elements: usize) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><circuit><version>1</version><attributes/><visualElements>",
    );
    for i in 0..elements {
        xml.push_str(&format!(
            "<visualElement><elementName>And</elementName><elementAttributes><entry><string>Label</string><string>{tag}{i}</string></entry></elementAttributes><pos x=\"{}\" y=\"{}\"/></visualElement>",
            (i % 200) * 20,
            (i / 200) * 20
        ));
    }
    xml.push_str("</visualElements><wires>");
    for i in 0..elements {
        xml.push_str(&format!(
            "<wire><p1 x=\"{}\" y=\"{}\"/><p2 x=\"{}\" y=\"{}\"/></wire>",
            (i % 200) * 20,
            (i / 200) * 20,
            (i % 200) * 20 + 10,
            (i / 200) * 20
        ));
    }
    xml.push_str("</wires></circuit>");
    xml
}

fn kill_writer_doc(target: &Path, expected_a: &Path, expected_b: &Path, ready: &Path) {
    let xml_a = large_doc_xml("A", 1000);
    let xml_b = large_doc_xml("B", 1000);
    let mut doc_a = SchematicDocument::from_xml(&xml_a).unwrap();
    let mut doc_b = SchematicDocument::from_xml(&xml_b).unwrap();
    // Expected bytes are exactly what `save_as` emits (normalized XML).
    fs::write(expected_a, doc_a.to_xml()).unwrap();
    fs::write(expected_b, doc_b.to_xml()).unwrap();
    fs::write(target, doc_a.to_xml()).unwrap();
    fs::write(ready, b"ready").unwrap();
    loop {
        if doc_b.save_as(target).is_err() {
            std::thread::sleep(Duration::from_millis(1));
        }
        if doc_a.save_as(target).is_err() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

fn kill_writer_config(target: &Path, expected_a: &Path, expected_b: &Path, ready: &Path) {
    let recent = |prefix: &str| -> Vec<String> {
        (0..2000)
            .map(|i| format!("C:/work/{prefix}{i:04}.dig"))
            .collect()
    };
    let cfg_a = AppConfig {
        theme: ThemeChoice::Inkline,
        language: Language::En,
        show_grid: true,
        left_panel: true,
        right_panel: true,
        recent_files: recent("A"),
        extra: Default::default(),
        ..Default::default()
    };
    let cfg_b = AppConfig {
        theme: ThemeChoice::Graphite,
        language: Language::Zh,
        show_grid: false,
        left_panel: false,
        right_panel: true,
        recent_files: recent("B"),
        extra: Default::default(),
        ..Default::default()
    };
    save_to(expected_a, &cfg_a).unwrap();
    save_to(expected_b, &cfg_b).unwrap();
    save_to(target, &cfg_a).unwrap();
    fs::write(ready, b"ready").unwrap();
    loop {
        if save_to(target, &cfg_b).is_err() {
            std::thread::sleep(Duration::from_millis(1));
        }
        if save_to(target, &cfg_a).is_err() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Child-process entry point driven by `scripts/sup_kill_test.py`.
///
/// Without `DIGITAL_RS_KILL_MODE` this test returns immediately so a normal
/// `cargo test --test sup_bench` run is unaffected.
#[test]
fn kill_writer_child() {
    let Ok(mode) = std::env::var("DIGITAL_RS_KILL_MODE") else {
        return;
    };
    let target = PathBuf::from(std::env::var("DIGITAL_RS_KILL_TARGET").expect("target"));
    let expected_a =
        PathBuf::from(std::env::var("DIGITAL_RS_KILL_EXPECTED_A").expect("expected_a"));
    let expected_b =
        PathBuf::from(std::env::var("DIGITAL_RS_KILL_EXPECTED_B").expect("expected_b"));
    let ready = PathBuf::from(std::env::var("DIGITAL_RS_KILL_READY").expect("ready"));
    match mode.as_str() {
        "doc" => kill_writer_doc(&target, &expected_a, &expected_b, &ready),
        "config" => kill_writer_config(&target, &expected_a, &expected_b, &ready),
        other => panic!("unknown DIGITAL_RS_KILL_MODE: {other}"),
    }
}
