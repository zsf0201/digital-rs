//! ZIP export (port of `gui/ExportZipAction.java`).
//!
//! Packs the current `.dig` file, all referenced custom subcircuits and
//! external files referenced by circuit/element attributes (HDL code files,
//! preload programs, ROM files) flat into a ZIP archive and adds a
//! `MANIFEST.TXT` with `Main-Circuit: <name>`.

use crate::dig::DigFile;
use crate::importer::FileLocator;
use crate::library::Library;
use digital_core::attrs::{AttrValue, Attrs};
use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipExportError {
    pub message: String,
}

impl ZipExportError {
    pub fn new(message: impl Into<String>) -> Self {
        ZipExportError {
            message: message.into(),
        }
    }
}

impl fmt::Display for ZipExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ZipExportError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
}

const FILE_KEYS: &[&str] = &["CodeFile", "preloadProgramFile", "lastDataFile", "romFile"];

const DOS_TIME: u16 = 0;
// 2026-01-01 00:00:00
const DOS_DATE: u16 = ((2026 - 1980) << 9) | (1 << 5) | 1;

fn crc32_table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (i, entry) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *entry = c;
        }
        table
    })
}

pub fn crc32(data: &[u8]) -> u32 {
    let table = crc32_table();
    let mut crc = 0xFFFF_FFFFu32;
    for b in data {
        crc = table[((crc ^ *b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

/// Builds a ZIP archive with stored (uncompressed) entries.
pub fn build_zip(entries: &[ZipEntry]) -> Result<Vec<u8>, ZipExportError> {
    if entries.len() > u16::MAX as usize {
        return Err(ZipExportError::new("Too many entries for a ZIP file."));
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let name = entry.name.as_bytes();
        if name.len() > u16::MAX as usize {
            return Err(ZipExportError::new("ZIP entry name too long."));
        }
        if entry.data.len() > u32::MAX as usize {
            return Err(ZipExportError::new("ZIP entry too large."));
        }
        let crc = crc32(&entry.data);
        let offset = out.len() as u32;
        // Local file header
        push_u32(&mut out, 0x0403_4b50);
        push_u16(&mut out, 20);
        push_u16(&mut out, 0x0800); // UTF-8 names
        push_u16(&mut out, 0); // stored
        push_u16(&mut out, DOS_TIME);
        push_u16(&mut out, DOS_DATE);
        push_u32(&mut out, crc);
        push_u32(&mut out, entry.data.len() as u32);
        push_u32(&mut out, entry.data.len() as u32);
        push_u16(&mut out, name.len() as u16);
        push_u16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(&entry.data);

        // Central directory header
        push_u32(&mut central, 0x0201_4b50);
        push_u16(&mut central, 20);
        push_u16(&mut central, 20);
        push_u16(&mut central, 0x0800);
        push_u16(&mut central, 0);
        push_u16(&mut central, DOS_TIME);
        push_u16(&mut central, DOS_DATE);
        push_u32(&mut central, crc);
        push_u32(&mut central, entry.data.len() as u32);
        push_u32(&mut central, entry.data.len() as u32);
        push_u16(&mut central, name.len() as u16);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u16(&mut central, 0);
        push_u32(&mut central, 0);
        push_u32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    // End of central directory
    push_u32(&mut out, 0x0605_4b50);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    push_u16(&mut out, entries.len() as u16);
    push_u16(&mut out, entries.len() as u16);
    push_u32(&mut out, cd_size);
    push_u32(&mut out, cd_offset);
    push_u16(&mut out, 0);
    Ok(out)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn zip_err(detail: impl fmt::Display) -> ZipExportError {
    ZipExportError::new(format!("Error writing the ZIP file.: {detail}"))
}

struct ZipBuilder<'a> {
    origin: PathBuf,
    library: &'a Library,
    entries: Vec<ZipEntry>,
    added_paths: HashSet<PathBuf>,
    added_names: HashSet<String>,
    element_set: HashSet<String>,
    visited_circuits: HashSet<PathBuf>,
}

impl<'a> ZipBuilder<'a> {
    fn add_file(&mut self, path: &Path) -> Result<(), ZipExportError> {
        let key = canonical(path);
        if self.added_paths.contains(&key) {
            return Ok(());
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| zip_err(format!("invalid file name: {}", path.display())))?
            .to_string();
        if self.added_names.contains(&name) {
            return Err(zip_err(format!("duplicate entry {name}")));
        }
        let data = std::fs::read(path).map_err(|e| zip_err(format!("{} ({e})", path.display())))?;
        self.added_paths.insert(key);
        self.added_names.insert(name.clone());
        self.entries.push(ZipEntry { name, data });
        Ok(())
    }

    fn resolve_external(&self, path_str: &str) -> PathBuf {
        let mut locator = FileLocator::new(Path::new(path_str)).set_base_file(&self.origin);
        if let Some(root) = self.library.root() {
            locator = locator.set_library_root(root);
        }
        locator.locate().unwrap_or_else(|| PathBuf::from(path_str))
    }

    fn add_external(&mut self, path_str: &str) -> Result<(), ZipExportError> {
        let path_str = path_str.trim();
        if path_str.is_empty() {
            return Ok(());
        }
        let path = self.resolve_external(path_str);
        if !path.is_file() {
            return Err(zip_err(format!("file not found: {path_str}")));
        }
        self.add_file(&path)
    }

    fn add_files_in_attributes(&mut self, attrs: &Attrs) -> Result<(), ZipExportError> {
        for key in FILE_KEYS {
            if let Some(v) = attrs.get(key) {
                let s = v.deep_text();
                self.add_external(&s)?;
            }
        }
        for (_, v) in attrs.iter() {
            let mut rom_files = Vec::new();
            collect_rom_files(v, &mut rom_files);
            for f in rom_files {
                self.add_external(&f)?;
            }
        }
        Ok(())
    }

    fn add_circuit(&mut self, path: &Path) -> Result<(), ZipExportError> {
        let key = canonical(path);
        if !self.visited_circuits.insert(key) {
            return Ok(());
        }
        self.add_file(path)?;
        let text = std::fs::read_to_string(path)
            .map_err(|e| zip_err(format!("{} ({e})", path.display())))?;
        let file = DigFile::parse(&text, Some(path))
            .map_err(|e| zip_err(format!("{} ({e})", path.display())))?;
        let data = file.circuit();
        for el in &data.elements {
            if self.element_set.insert(el.element_name.clone())
                && let Some(sub) = self.library.resolve(&el.element_name)
            {
                let sub = sub.to_path_buf();
                self.add_circuit(&sub)?;
            }
            self.add_files_in_attributes(&el.attributes)?;
        }
        self.add_files_in_attributes(&data.attributes)?;
        Ok(())
    }
}

fn collect_rom_files(value: &AttrValue, out: &mut Vec<String>) {
    if let AttrValue::Tagged { tag, children, .. } = value {
        if tag == "romFile" {
            if let Some(first) = children.first() {
                let s = first.deep_text();
                if !s.trim().is_empty() {
                    out.push(s);
                }
            }
            return;
        }
        for c in children {
            collect_rom_files(c, out);
        }
    }
}

/// Java `ExportZipAction`: builds the ZIP archive for `circuit_path`.
pub fn export_zip(circuit_path: &Path, library: &Library) -> Result<Vec<u8>, ZipExportError> {
    let origin = circuit_path.to_path_buf();
    let mut builder = ZipBuilder {
        origin: origin.clone(),
        library,
        entries: Vec::new(),
        added_paths: HashSet::new(),
        added_names: HashSet::new(),
        element_set: HashSet::new(),
        visited_circuits: HashSet::new(),
    };
    builder.add_circuit(circuit_path)?;
    if let Some(name) = origin.file_name().and_then(|s| s.to_str()) {
        if builder.added_names.contains("MANIFEST.TXT") {
            return Err(zip_err("duplicate entry MANIFEST.TXT"));
        }
        builder.entries.push(ZipEntry {
            name: "MANIFEST.TXT".to_string(),
            data: format!("Main-Circuit: {name}\n").into_bytes(),
        });
    }
    build_zip(&builder.entries)
}

/// Writes the ZIP archive for `circuit_path` to `out_path`.
pub fn export_zip_to_file(
    circuit_path: &Path,
    library: &Library,
    out_path: &Path,
) -> Result<(), ZipExportError> {
    let bytes = export_zip(circuit_path, library)?;
    std::fs::write(out_path, bytes).map_err(|e| zip_err(format!("{} ({e})", out_path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_stored_zip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos + 4 <= bytes.len() {
            let sig = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap());
            if sig != 0x0403_4b50 {
                break;
            }
            let flags = u16::from_le_bytes(bytes[pos + 6..pos + 8].try_into().unwrap());
            let method = u16::from_le_bytes(bytes[pos + 8..pos + 10].try_into().unwrap());
            assert_eq!(method, 0);
            assert_eq!(flags & 0x0800, 0x0800);
            let crc = u32::from_le_bytes(bytes[pos + 14..pos + 18].try_into().unwrap());
            let comp = u32::from_le_bytes(bytes[pos + 18..pos + 22].try_into().unwrap()) as usize;
            let uncomp = u32::from_le_bytes(bytes[pos + 22..pos + 26].try_into().unwrap()) as usize;
            assert_eq!(comp, uncomp);
            let name_len =
                u16::from_le_bytes(bytes[pos + 26..pos + 28].try_into().unwrap()) as usize;
            let extra_len =
                u16::from_le_bytes(bytes[pos + 28..pos + 30].try_into().unwrap()) as usize;
            let name_start = pos + 30;
            let data_start = name_start + name_len + extra_len;
            let name =
                String::from_utf8(bytes[name_start..name_start + name_len].to_vec()).unwrap();
            let data = bytes[data_start..data_start + comp].to_vec();
            assert_eq!(crc32(&data), crc);
            out.push((name, data));
            pos = data_start + comp;
        }
        out
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "digital_rs_zip_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn zip_packs_circuit_subcircuits_and_external_files() {
        let dir = temp_dir("pack");
        let main = dir.join("main.dig");
        let main_xml = r#"<circuit>
  <version>1</version>
  <attributes>
    <entry><string>preloadProgramFile</string><string>prog.hex</string></entry>
    <entry><string>romContent</string>
      <romList><roms><entry><string>ROM1</string>
        <romFile><romFile>rom.hex</romFile><bigEndian>false</bigEndian></romFile>
      </entry></roms></romList>
    </entry>
  </attributes>
  <visualElements>
    <visualElement><elementName>sub.dig</elementName><elementAttributes/><pos x="0" y="0"/></visualElement>
    <visualElement><elementName>sub.dig</elementName><elementAttributes/><pos x="20" y="0"/></visualElement>
    <visualElement><elementName>External</elementName>
      <elementAttributes>
        <entry><string>CodeFile</string><string>code.vhd</string></entry>
      </elementAttributes>
      <pos x="40" y="0"/>
    </visualElement>
  </visualElements>
  <wires/>
</circuit>"#;
        std::fs::write(&main, main_xml).unwrap();
        std::fs::write(
            dir.join("sub.dig"),
            r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>sub2.dig</elementName><elementAttributes/><pos x="0" y="0"/></visualElement>
<visualElement><elementName>External</elementName><elementAttributes>
<entry><string>CodeFile</string><string>sub.vhd</string></entry>
</elementAttributes><pos x="20" y="0"/></visualElement>
</visualElements><wires/></circuit>"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("sub2.dig"),
            "<circuit><version>1</version><visualElements/><wires/></circuit>",
        )
        .unwrap();
        std::fs::write(dir.join("code.vhd"), "entity main is end;").unwrap();
        std::fs::write(dir.join("sub.vhd"), "entity sub is end;").unwrap();
        std::fs::write(dir.join("prog.hex"), "v2.0 raw\n1\n").unwrap();
        std::fs::write(dir.join("rom.hex"), "v2.0 raw\n2\n").unwrap();

        let lib = Library::scan(&dir);
        let bytes = export_zip(&main, &lib).unwrap();
        let entries = read_stored_zip(&bytes);
        let names: Vec<&str> = entries.iter().map(|(n, _)| n.as_str()).collect();
        for expected in [
            "main.dig",
            "sub.dig",
            "sub2.dig",
            "code.vhd",
            "sub.vhd",
            "prog.hex",
            "rom.hex",
            "MANIFEST.TXT",
        ] {
            assert!(names.contains(&expected), "missing {expected}: {names:?}");
        }
        assert_eq!(names.len(), 8);
        let manifest = entries.iter().find(|(n, _)| n == "MANIFEST.TXT").unwrap();
        assert_eq!(manifest.1, b"Main-Circuit: main.dig\n");
        let code = entries.iter().find(|(n, _)| n == "code.vhd").unwrap();
        assert_eq!(code.1, b"entity main is end;");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_reports_missing_external_file() {
        let dir = temp_dir("missing");
        let main = dir.join("main.dig");
        std::fs::write(
            &main,
            r#"<circuit><version>1</version><attributes>
<entry><string>CodeFile</string><string>missing.vhd</string></entry>
</attributes><visualElements/><wires/></circuit>"#,
        )
        .unwrap();
        let lib = Library::scan(&dir);
        let err = export_zip(&main, &lib).unwrap_err();
        assert!(
            err.message.starts_with("Error writing the ZIP file."),
            "{}",
            err.message
        );
        assert!(err.message.contains("missing.vhd"), "{}", err.message);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zip_to_file_writes_archive() {
        let dir = temp_dir("file");
        let main = dir.join("main.dig");
        std::fs::write(
            &main,
            "<circuit><version>1</version><visualElements/><wires/></circuit>",
        )
        .unwrap();
        let lib = Library::scan(&dir);
        let out = dir.join("out.zip");
        export_zip_to_file(&main, &lib, &out).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        let entries = read_stored_zip(&bytes);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "main.dig");
        assert_eq!(entries[1].0, "MANIFEST.TXT");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
