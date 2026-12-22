//! Element library discovery: custom `.dig` subcircuits found relative to the
//! currently opened circuit (Java `ElementLibrary.setRootFilePath`).

use crate::dig::{CircuitData, DigFile};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Library {
    root: Option<PathBuf>,
    /// element name (file name, e.g. `FullAdder.dig`) -> absolute path
    by_name: BTreeMap<String, PathBuf>,
}

impl Library {
    pub fn empty() -> Self {
        Library::default()
    }

    /// Scans `root` recursively for `.dig` files (sorted deterministically).
    pub fn scan(root: &Path) -> Self {
        let mut lib = Library {
            root: Some(root.to_path_buf()),
            by_name: BTreeMap::new(),
        };
        let mut files = Vec::new();
        collect_dig(root, &mut files, 0);
        files.sort();
        for p in files {
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                lib.by_name.insert(name.to_string(), p.clone());
                // also allow relative paths with forward slashes
                if let Ok(rel) = p.strip_prefix(root) {
                    let key = rel.to_string_lossy().replace('\\', "/");
                    lib.by_name.entry(key).or_insert(p);
                }
            }
        }
        lib
    }

    /// Adds all elements of `other` that are not already known (the primary
    /// circuit-relative library keeps precedence). Used for the bundled `lib/`
    /// next to the executable, mirroring `ElementLibrary`'s default library.
    pub fn merge(&mut self, other: Library) {
        for (k, v) in other.by_name {
            self.by_name.entry(k).or_insert(v);
        }
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.by_name.keys()
    }

    /// Resolves an elementName like `FullAdder.dig` or `sub/FullAdder.dig`.
    pub fn resolve(&self, element_name: &str) -> Option<&Path> {
        let normalized = element_name.replace('\\', "/");
        if let Some(p) = self.by_name.get(&normalized) {
            return Some(p);
        }
        let base = normalized.rsplit('/').next().unwrap_or(&normalized);
        self.by_name.get(base).map(|p| p.as_path())
    }

    /// Loads and parses the referenced subcircuit.
    pub fn load(&self, element_name: &str) -> Result<CircuitData, String> {
        let path = self
            .resolve(element_name)
            .ok_or_else(|| format!("Element not found: {element_name}"))?;
        let file = DigFile::read(path)?;
        Ok(file.circuit())
    }
}

fn collect_dig(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 16 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_dig(&p, out, depth + 1);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("dig"))
            == Some(true)
        {
            out.push(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_and_resolve() {
        let base = std::env::temp_dir().join(format!("digital_rs_libtest_{}", std::process::id()));
        let sub = base.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(
            base.join("A.dig"),
            "<circuit><version>1</version></circuit>",
        )
        .unwrap();
        std::fs::write(sub.join("B.dig"), "<circuit><version>1</version></circuit>").unwrap();
        let lib = Library::scan(&base);
        assert_eq!(lib.len(), 3); // A.dig, B.dig, sub/B.dig
        assert!(lib.resolve("A.dig").is_some());
        assert!(lib.resolve("B.dig").is_some());
        assert!(lib.resolve("sub/B.dig").is_some());
        assert!(lib.resolve("C.dig").is_none());
        assert_eq!(lib.load("A.dig").unwrap().version, "1");
        let _ = std::fs::remove_dir_all(&base);
    }
}
