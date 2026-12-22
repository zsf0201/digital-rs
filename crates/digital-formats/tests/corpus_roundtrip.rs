//! Corpus-level checks that only run when `DIGITAL_REF_CORPUS` points at a
//! reference tree (the read-only checkout of Helmut Neemann's Digital).
//!
//! Set it to e.g. `D:/digital-ref/Digital` to validate the lossless XML
//! round trip over every `.dig` file found below `src/main/dig` and
//! `src/test/resources/dig`.

use digital_formats::DigFile;
use std::path::{Path, PathBuf};

fn collect(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect(&p, out, depth + 1);
        } else if p.extension().and_then(|e| e.to_str()) == Some("dig") {
            out.push(p);
        }
    }
}

#[test]
fn lossless_roundtrip_over_reference_corpus() {
    let Some(root) = std::env::var_os("DIGITAL_REF_CORPUS") else {
        eprintln!("DIGITAL_REF_CORPUS not set; skipping corpus round trip");
        return;
    };
    let root = PathBuf::from(root);
    let mut files = Vec::new();
    for sub in ["src/main/dig", "src/test/resources/dig"] {
        let dir = root.join(sub);
        if dir.is_dir() {
            collect(&dir, &mut files, 0);
        }
    }
    assert!(
        !files.is_empty(),
        "no .dig files found below {}",
        root.display()
    );
    let mut errors = Vec::new();
    let total = files.len();
    for f in &files {
        let text = match std::fs::read_to_string(f) {
            Ok(t) => t,
            Err(e) => {
                errors.push(format!("{}: read error {e}", f.display()));
                continue;
            }
        };
        let doc = match DigFile::parse(&text, Some(f)) {
            Ok(d) => d,
            Err(e) => {
                errors.push(format!("{}: parse error {e}", f.display()));
                continue;
            }
        };
        let _ = doc.circuit();
        let written = doc.to_xml();
        match DigFile::parse(&written, Some(f)) {
            Ok(again) if again.root == doc.root => {}
            Ok(_) => errors.push(format!("{}: tree changed after round trip", f.display())),
            Err(e) => errors.push(format!("{}: reparse error {e}", f.display())),
        }
    }
    assert!(
        errors.is_empty(),
        "{} of {} files failed:\n{}",
        errors.len(),
        total,
        errors.join("\n")
    );
    eprintln!("lossless round trip ok for {total} .dig files");
}
