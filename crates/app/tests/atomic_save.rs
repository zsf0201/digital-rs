//! SUP-07 atomic-save tests through the public `digital_rs::document` API.
//!
//! The document model writes to a sibling temp file, fsyncs it and renames it
//! over the target. These tests cover:
//! - round-trip and overwrite without leftover temp files;
//! - failure paths (missing path, target is a directory, parent is a file,
//!   read-only target on Windows) leaving the old file and `dirty` intact;
//! - crash leftovers (stale/truncated `.tmp` files, truncated target);
//! - concurrent writers to the same path never exposing a partial file;
//! - large-document save round-trip (and timing when the Conway corpus exists).
//!
//! Note: the public API has no injectable I/O hook, so a true mid-write
//! process kill cannot be simulated in-process; the stale-temp and concurrent
//! writer cases exercise the same on-disk states instead.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use digital_rs::document::SchematicDocument;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "digital-rs-atomic-{tag}-{}-{stamp}",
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

fn temp_leftovers(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".tmp"))
        .collect()
}

fn sample_doc() -> SchematicDocument {
    let mut doc = SchematicDocument::new_empty();
    doc.add_element("And", (100, 100), &[]);
    doc.add_element("Not", (200, 100), &[]);
    doc.add_wire((100, 100), (200, 100));
    doc
}

#[test]
fn save_as_roundtrip_and_atomic_overwrite() {
    let dir = TempDir::new("roundtrip");
    let path = dir.path().join("circuit.dig");
    let mut doc = sample_doc();
    assert!(doc.dirty);
    doc.save_as(&path).unwrap();
    assert!(!doc.dirty);
    assert_eq!(doc.path.as_deref(), Some(path.as_path()));
    assert!(temp_leftovers(dir.path()).is_empty());

    let first = fs::read_to_string(&path).unwrap();
    let reopened = SchematicDocument::open(&path).unwrap();
    assert_eq!(reopened.to_xml(), doc.to_xml());
    assert_eq!(reopened.circuit().elements.len(), 2);
    assert_eq!(reopened.circuit().wires.len(), 1);

    // Overwrite with a longer document; the old file must be fully replaced.
    doc.add_element("Or", (300, 100), &[]);
    doc.add_element("XOr", (400, 100), &[]);
    assert!(doc.dirty);
    doc.save().unwrap();
    assert!(!doc.dirty);
    assert!(temp_leftovers(dir.path()).is_empty());
    let second = fs::read_to_string(&path).unwrap();
    assert_ne!(first, second);
    let reopened = SchematicDocument::open(&path).unwrap();
    assert_eq!(reopened.circuit().elements.len(), 4);
    assert_eq!(reopened.to_xml(), doc.to_xml());
}

#[test]
fn save_without_path_fails_and_keeps_dirty() {
    let mut doc = sample_doc();
    assert!(doc.path.is_none());
    let err = doc.save().unwrap_err();
    assert!(err.contains("save_as"), "unexpected error: {err}");
    assert!(doc.dirty, "failed save must not clear dirty");
    assert!(doc.path.is_none());
}

#[test]
fn failed_save_as_keeps_old_path_dirty_and_file() {
    let dir = TempDir::new("failed_save_as");
    let good = dir.path().join("good.dig");
    let mut doc = sample_doc();
    doc.save_as(&good).unwrap();
    let original = fs::read_to_string(&good).unwrap();

    doc.add_element("Or", (500, 500), &[]);
    assert!(doc.dirty);
    let expected_xml = doc.to_xml();

    // Parent path is a regular file, so create_dir_all fails before any write.
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, "not a directory").unwrap();
    let bad_target = blocker.join("nested").join("bad.dig");
    let err = doc.save_as(&bad_target).unwrap_err();
    assert!(!err.is_empty());
    assert!(doc.dirty, "failed save_as must keep dirty");
    assert_eq!(
        doc.path.as_deref(),
        Some(good.as_path()),
        "failed save_as must not adopt the new path"
    );
    assert_eq!(doc.to_xml(), expected_xml);
    assert_eq!(fs::read_to_string(&good).unwrap(), original);
    assert!(temp_leftovers(dir.path()).is_empty());
}

#[test]
fn save_to_directory_target_fails_cleanly() {
    let dir = TempDir::new("dir_target");
    let target = dir.path().join("target.dig");
    fs::create_dir_all(&target).unwrap();
    let mut doc = sample_doc();
    let err = doc.save_as(&target).unwrap_err();
    assert!(!err.is_empty());
    assert!(target.is_dir(), "directory target must be left untouched");
    assert!(doc.dirty);
    assert!(doc.path.is_none());
    assert!(temp_leftovers(dir.path()).is_empty());
}

#[test]
fn stale_temp_files_from_a_crash_do_not_break_load_or_save() {
    let dir = TempDir::new("stale_tmp");
    let path = dir.path().join("save.dig");
    let mut doc = sample_doc();
    doc.save_as(&path).unwrap();
    let old_xml = fs::read_to_string(&path).unwrap();

    // Simulate a crash after writing the temp file but before rename: the
    // target still holds the old complete version, the temp holds a partial
    // or complete new version.
    fs::write(dir.path().join("save.dig.tmp"), "<circuit><truncated").unwrap();
    fs::write(
        dir.path().join("save.dig.tmp-1234-5678-0"),
        "<circuit><version>1</version></circuit>",
    )
    .unwrap();

    let reopened = SchematicDocument::open(&path).unwrap();
    assert_eq!(reopened.to_xml(), old_xml);

    // Saving again must not clobber or trip over the stale temp files.
    doc.add_element("Or", (600, 600), &[]);
    doc.save().unwrap();
    assert!(!doc.dirty);
    let reopened = SchematicDocument::open(&path).unwrap();
    assert_eq!(reopened.circuit().elements.len(), 3);
    assert_eq!(reopened.to_xml(), doc.to_xml());
    // The stale files are still there (the writer picked a unique name), but
    // the target is complete and no *new* temp file was left behind.
    assert!(dir.path().join("save.dig.tmp").exists());
    let leftovers = temp_leftovers(dir.path());
    assert_eq!(
        leftovers.len(),
        2,
        "only the pre-existing stale temp files should remain: {leftovers:?}"
    );
}

#[test]
fn truncated_target_is_rejected_without_panicking() {
    let dir = TempDir::new("truncated");
    let path = dir.path().join("broken.dig");
    fs::write(&path, "<?xml version=\"1.0\"?><circuit><version>1").unwrap();
    let err = match SchematicDocument::open(&path) {
        Ok(_) => panic!("truncated document must not open"),
        Err(e) => e,
    };
    assert!(!err.is_empty());

    // A later atomic save replaces the broken file with a complete one.
    let mut doc = sample_doc();
    doc.save_as(&path).unwrap();
    let reopened = SchematicDocument::open(&path).unwrap();
    assert_eq!(reopened.circuit().elements.len(), 2);
}

#[test]
fn unknown_xml_survives_atomic_save() {
    let dir = TempDir::new("unknown_xml");
    let path = dir.path().join("unknown.dig");
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit customRoot="keep">
  <version>1</version>
  <attributes/>
  <visualElements>
    <visualElement>
      <elementName>And</elementName>
      <elementAttributes>
        <entry><string>futureAttr</string><futureType a="b">payload</futureType></entry>
      </elementAttributes>
      <pos x="20" y="40"/>
    </visualElement>
  </visualElements>
  <wires/>
  <futureExtension><inner>preserve &amp; me</inner></futureExtension>
</circuit>"#;
    let mut doc = SchematicDocument::from_xml(xml).unwrap();
    doc.save_as(&path).unwrap();
    let reopened = SchematicDocument::open(&path).unwrap();
    assert_eq!(reopened.to_xml(), doc.to_xml());
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("customRoot=\"keep\""));
    assert!(saved.contains("futureExtension"));
    assert!(saved.contains("futureType"));
    assert!(saved.contains("preserve &amp; me"));
}

#[cfg(windows)]
#[test]
fn locked_target_fails_and_preserves_old_file() {
    use std::os::windows::fs::OpenOptionsExt;

    let dir = TempDir::new("locked");
    let path = dir.path().join("locked.dig");
    let mut doc = sample_doc();
    doc.save_as(&path).unwrap();
    let original = fs::read_to_string(&path).unwrap();

    // Hold the target open with no sharing allowed: rename/remove both fail
    // with a sharing violation, simulating an antivirus/indexer lock.
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    doc.add_element("Or", (700, 700), &[]);
    let err = doc.save().unwrap_err();
    assert!(!err.is_empty());
    assert!(doc.dirty, "failed save must keep dirty");
    assert!(
        temp_leftovers(dir.path()).is_empty(),
        "temp file must be cleaned up after a failed rename"
    );
    drop(lock);
    assert_eq!(fs::read_to_string(&path).unwrap(), original);

    doc.save().unwrap();
    assert!(!doc.dirty);
    assert_eq!(
        SchematicDocument::open(&path)
            .unwrap()
            .circuit()
            .elements
            .len(),
        3
    );
    assert!(temp_leftovers(dir.path()).is_empty());
}

#[cfg(windows)]
#[test]
fn read_only_target_is_replaced_or_preserved_without_corruption() {
    let dir = TempDir::new("readonly");
    let path = dir.path().join("readonly.dig");
    let mut doc = sample_doc();
    doc.save_as(&path).unwrap();
    let original = fs::read_to_string(&path).unwrap();

    let original_perms = fs::metadata(&path).unwrap().permissions();
    let mut perms = original_perms.clone();
    perms.set_readonly(true);
    fs::set_permissions(&path, perms).unwrap();

    doc.add_element("Or", (700, 700), &[]);
    let expected_xml = doc.to_xml();
    match doc.save() {
        Ok(()) => {
            // MoveFileEx replaces read-only targets on some Windows builds.
            assert!(!doc.dirty);
            assert_eq!(fs::read_to_string(&path).unwrap(), expected_xml);
        }
        Err(err) => {
            assert!(!err.is_empty());
            assert!(doc.dirty, "failed save must keep dirty");
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
    }
    assert!(temp_leftovers(dir.path()).is_empty());

    fs::set_permissions(&path, original_perms).unwrap();
    doc.save().unwrap();
    assert!(!doc.dirty);
    assert_eq!(
        SchematicDocument::open(&path)
            .unwrap()
            .circuit()
            .elements
            .len(),
        3
    );
}

#[test]
fn concurrent_saves_never_expose_a_partial_file() {
    let dir = TempDir::new("concurrent");
    let path = Arc::new(dir.path().join("shared.dig"));
    let mut seed = sample_doc();
    seed.save_as(&path).unwrap();

    let mut handles = Vec::new();
    for worker in 0..4usize {
        let path = Arc::clone(&path);
        handles.push(thread::spawn(move || {
            let mut doc = SchematicDocument::new_empty();
            for i in 0..(worker + 1) * 3 {
                doc.add_element("And", ((i as i64) * 20, (worker as i64) * 40), &[]);
            }
            let mut successes = 0usize;
            let mut failures = 0usize;
            for _ in 0..12 {
                match doc.save_as(&path) {
                    Ok(()) => successes += 1,
                    Err(_) => failures += 1,
                }
            }
            (successes, failures)
        }));
    }
    let mut total_successes = 0usize;
    for handle in handles {
        let (successes, _failures) = handle.join().unwrap();
        total_successes += successes;
    }
    assert!(
        total_successes > 0,
        "at least one concurrent save must succeed"
    );

    // Whatever interleaving happened, the target must be a complete document
    // written by one of the workers (3, 6, 9 or 12 elements).
    let reopened = SchematicDocument::open(&path).expect("final file must be valid XML");
    let count = reopened.circuit().elements.len();
    assert!(
        [3, 6, 9, 12].contains(&count),
        "unexpected element count {count}; file was partially written"
    );
    assert!(
        temp_leftovers(dir.path()).is_empty(),
        "no temp files may remain: {:?}",
        temp_leftovers(dir.path())
    );
}

#[test]
fn large_synthetic_document_roundtrips() {
    let dir = TempDir::new("large");
    let path = dir.path().join("large.dig");
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><circuit><version>1</version><attributes/><visualElements>",
    );
    let elements = 3000usize;
    for i in 0..elements {
        xml.push_str(&format!(
            "<visualElement><elementName>And</elementName><elementAttributes><entry><string>Label</string><string>G{i}</string></entry></elementAttributes><pos x=\"{}\" y=\"{}\"/></visualElement>",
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

    let mut doc = SchematicDocument::from_xml(&xml).unwrap();
    assert_eq!(doc.circuit().elements.len(), elements);
    assert_eq!(doc.circuit().wires.len(), elements);
    let start = Instant::now();
    doc.save_as(&path).unwrap();
    let elapsed = start.elapsed();
    assert!(!doc.dirty);
    let reopened = SchematicDocument::open(&path).unwrap();
    assert_eq!(reopened.circuit().elements.len(), elements);
    assert_eq!(reopened.circuit().wires.len(), elements);
    assert_eq!(reopened.to_xml(), doc.to_xml());
    assert!(temp_leftovers(dir.path()).is_empty());
    eprintln!(
        "large synthetic save: {} bytes in {:.1} ms",
        fs::metadata(&path).unwrap().len(),
        elapsed.as_secs_f64() * 1000.0
    );
    assert!(
        elapsed < Duration::from_secs(5),
        "large save took too long: {elapsed:?}"
    );
}

#[test]
fn conway_corpus_save_roundtrip_if_available() {
    let conway =
        Path::new("D:/digital-ref/Digital-v0.31/Digital/examples/sequential/conway/Conway.dig");
    if !conway.is_file() {
        eprintln!(
            "skipping Conway corpus test: {} not found",
            conway.display()
        );
        return;
    }
    let dir = TempDir::new("conway");
    let target = dir.path().join("Conway.dig");
    let mut doc = SchematicDocument::open(conway).unwrap();
    let serialize_start = Instant::now();
    let original_xml = doc.to_xml();
    let serialize_elapsed = serialize_start.elapsed();
    let start = Instant::now();
    doc.save_as(&target).unwrap();
    let elapsed = start.elapsed();
    assert!(!doc.dirty);
    let reopened = SchematicDocument::open(&target).unwrap();
    assert_eq!(reopened.to_xml(), original_xml);
    assert!(temp_leftovers(dir.path()).is_empty());
    let size = fs::metadata(&target).unwrap().len();
    eprintln!(
        "Conway save: {:.2} MB in {:.1} ms (to_xml {:.1} ms; SUP-07 target <= 50 ms)",
        size as f64 / (1024.0 * 1024.0),
        elapsed.as_secs_f64() * 1000.0,
        serialize_elapsed.as_secs_f64() * 1000.0
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "Conway save took too long: {elapsed:?}"
    );
}
