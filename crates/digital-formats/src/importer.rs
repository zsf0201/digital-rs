//! ROM/RAM data importers (port of `de.neemann.digital.core.memory.importer.*`).
//!
//! Supported formats:
//! - Logisim hex (`v2.0 raw`, whitespace separated hex words, `count*value`
//!   repeats and `#` comments)
//! - Intel HEX (data, EOF, extended segment address and extended linear
//!   address records, checksum validation)
//! - raw binary
//!
//! Byte oriented formats are packed into words according to the destination
//! bit width and endianness (`DataFieldValueArray` / `ByteArrayFromValueArray`).

use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportError {
    pub message: String,
}

impl ImportError {
    pub fn new(message: impl Into<String>) -> Self {
        ImportError {
            message: message.into(),
        }
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ImportError {}

/// Java `ValueArray`: a word oriented destination for imported data.
pub trait ValueArray {
    fn set(&mut self, index: usize, value: u64);
    fn get(&self, index: usize) -> u64;
    fn bytes_per_value(&self) -> usize;
}

/// Java `ByteArray`: a byte oriented destination for Intel HEX / binary data.
pub trait ByteArray {
    fn set(&mut self, index: usize, byte: u8);
}

/// Java `DataField`: a growable array of 64 bit words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataField {
    data: Vec<u64>,
}

impl DataField {
    pub fn new(size: usize) -> Self {
        DataField {
            data: vec![0; size],
        }
    }

    pub fn from_vec(data: Vec<u64>) -> Self {
        DataField { data }
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.iter().all(|v| *v == 0)
    }

    pub fn data(&self) -> &[u64] {
        &self.data
    }

    /// Java `DataField.setData(addr, value)`: grows the field to
    /// `max(addr * 2, 32)` entries when needed.
    pub fn set_data(&mut self, addr: usize, value: u64) {
        if addr >= self.data.len() {
            let new_len = addr.saturating_mul(2).max(32);
            self.data.resize(new_len, 0);
        }
        self.data[addr] = value;
    }

    /// Java `DataField.getDataWord(addr)`: out of range reads return 0.
    pub fn get_data_word(&self, addr: usize) -> u64 {
        self.data.get(addr).copied().unwrap_or(0)
    }

    /// Java `DataField.trim()`: removes trailing zero words.
    pub fn trim(&mut self) -> usize {
        while self.data.last() == Some(&0) {
            self.data.pop();
        }
        self.data.len()
    }

    /// Java `DataField.trimValues(addrBits, dataBits)`.
    pub fn trim_values(&mut self, addr_bits: u32, data_bits: u32) {
        let max_len = if addr_bits >= 63 {
            usize::MAX
        } else {
            1usize << addr_bits
        };
        if self.data.len() > max_len {
            self.data.truncate(max_len);
        }
        self.trim();
        let mask = digital_core::bits::mask(data_bits);
        for v in &mut self.data {
            *v &= mask;
        }
    }

    /// Java `DataField.saveTo(Writer)` (`v2.0 raw` format).
    pub fn save_to_string(&mut self) -> String {
        self.trim();
        let mut out = String::from("v2.0 raw\n");
        if self.data.is_empty() {
            return out;
        }
        let mut akt = self.data[0];
        let mut count = 1usize;
        for &now in &self.data[1..] {
            if now == akt {
                count += 1;
            } else {
                write_chunk(&mut out, akt, count);
                akt = now;
                count = 1;
            }
        }
        write_chunk(&mut out, akt, count);
        out
    }
}

fn write_chunk(out: &mut String, value: u64, count: usize) {
    if count < 4 {
        for _ in 0..count {
            out.push_str(&format!("{value:x}\n"));
        }
    } else {
        out.push_str(&format!("{count}*{value:x}\n"));
    }
}

/// Java `DataFieldValueArray`: maps words of a [`DataField`] to a
/// [`ValueArray`] using the byte width derived from `bits`.
pub struct DataFieldValueArray<'a> {
    field: &'a mut DataField,
    bytes: usize,
}

impl<'a> DataFieldValueArray<'a> {
    pub fn new(field: &'a mut DataField, bits: u32) -> Self {
        // Java: bytes = (bits - 1) / 8 + 1 (integer division truncates to zero).
        let bytes = (((bits as i64) - 1) / 8 + 1).max(1) as usize;
        DataFieldValueArray { field, bytes }
    }

    pub fn field(&self) -> &DataField {
        self.field
    }

    pub fn field_mut(&mut self) -> &mut DataField {
        self.field
    }
}

impl ValueArray for DataFieldValueArray<'_> {
    fn set(&mut self, index: usize, value: u64) {
        self.field.set_data(index, value);
    }

    fn get(&self, index: usize) -> u64 {
        self.field.get_data_word(index)
    }

    fn bytes_per_value(&self) -> usize {
        self.bytes
    }
}

/// Java `ByteArrayFromValueArray`: packs bytes into words of a [`ValueArray`].
pub struct ByteArrayFromValueArray<'a> {
    values: &'a mut dyn ValueArray,
    div: usize,
    big_endian: bool,
}

impl<'a> ByteArrayFromValueArray<'a> {
    pub fn new(values: &'a mut dyn ValueArray, big_endian: bool) -> Self {
        let div = values.bytes_per_value().max(1);
        ByteArrayFromValueArray {
            values,
            div,
            big_endian,
        }
    }
}

impl ByteArray for ByteArrayFromValueArray<'_> {
    fn set(&mut self, addr: usize, byte: u8) {
        let a = addr / self.div;
        let mut b = addr % self.div;
        if self.big_endian {
            b = self.div - b - 1;
        }
        let mut val = self.values.get(a);
        // Java shifts a long by (b * 8) with the shift count taken modulo 64.
        val |= ((byte as u64) & 0xff).wrapping_shl((b * 8) as u32);
        self.values.set(a, val);
    }
}

/// Java `MultiValueArray`: interleaves words across several memories.
pub struct MultiValueArray<'a> {
    arrays: Vec<Box<dyn ValueArray + 'a>>,
    bytes: usize,
}

impl<'a> MultiValueArray<'a> {
    pub fn new(arrays: Vec<Box<dyn ValueArray + 'a>>) -> Result<Self, ImportError> {
        if arrays.is_empty() {
            return Err(ImportError::new(
                "No program memory found! The program memory needs to be flagged as such.",
            ));
        }
        let bytes = arrays[0].bytes_per_value();
        for a in &arrays[1..] {
            if a.bytes_per_value() != bytes {
                return Err(ImportError::new(
                    "All memories into which data are to be loaded require the same bit width.",
                ));
            }
        }
        Ok(MultiValueArray { arrays, bytes })
    }
}

impl ValueArray for MultiValueArray<'_> {
    fn set(&mut self, index: usize, value: u64) {
        let count = self.arrays.len();
        let a = index / count;
        let b = index % count;
        self.arrays[b].set(a, value);
    }

    fn get(&self, index: usize) -> u64 {
        let count = self.arrays.len();
        let a = index / count;
        let b = index % count;
        self.arrays[b].get(a)
    }

    fn bytes_per_value(&self) -> usize {
        self.bytes
    }
}

// ---------------------------------------------------------------------------
// Logisim hex reader
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Char(char),
    Eof,
}

struct LogisimTokenizer<'a> {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    _src: &'a str,
}

impl<'a> LogisimTokenizer<'a> {
    fn new(src: &'a str) -> Self {
        LogisimTokenizer {
            chars: src.chars().collect(),
            pos: 0,
            line: 1,
            _src: src,
        }
    }

    fn is_word_char(c: char) -> bool {
        c.is_ascii_hexdigit() || c == 'x' || c == 'X'
    }

    fn next_token(&mut self) -> Token {
        loop {
            let Some(&c) = self.chars.get(self.pos) else {
                return Token::Eof;
            };
            if c == '\n' {
                self.line += 1;
                self.pos += 1;
                continue;
            }
            if c == '\r' || (c as u32) <= b' ' as u32 {
                self.pos += 1;
                continue;
            }
            if c == '#' {
                while let Some(&c) = self.chars.get(self.pos) {
                    if c == '\n' {
                        break;
                    }
                    self.pos += 1;
                }
                continue;
            }
            if Self::is_word_char(c) {
                let mut s = String::new();
                while let Some(&c) = self.chars.get(self.pos) {
                    if Self::is_word_char(c) {
                        s.push(c);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                return Token::Word(s);
            }
            self.pos += 1;
            return Token::Char(c);
        }
    }
}

fn invalid_number(s: &str, pos: usize) -> ImportError {
    ImportError::new(format!(
        "The string {s} is not a valid number (pos {})!",
        pos + 1
    ))
}

fn decode_radix(s: &str, start: usize, radix: u32) -> Result<u64, ImportError> {
    let chars: Vec<char> = s.chars().collect();
    let mut val = 0u64;
    let mut p = start;
    while p < chars.len() {
        let Some(d) = chars[p].to_digit(radix) else {
            return Err(invalid_number(s, p));
        };
        val = val.wrapping_mul(radix as u64).wrapping_add(d as u64);
        p += 1;
    }
    Ok(val)
}

fn decode_hex_long(s: &str) -> Result<u64, ImportError> {
    let chars: Vec<char> = s.chars().collect();
    let start = if chars.len() > 2 && chars[0] == '0' && (chars[1] == 'x' || chars[1] == 'X') {
        2
    } else {
        0
    };
    decode_radix(s, start, 16)
}

/// Java `LogisimReader.read(ValueArray)`.
pub fn read_logisim_str(text: &str, values: &mut dyn ValueArray) -> Result<(), ImportError> {
    let mut lines = text.split_inclusive('\n');
    let header_line = lines.next().unwrap_or("");
    let header = header_line.trim_end_matches('\n').trim_end_matches('\r');
    if header != "v2.0 raw" {
        return Err(ImportError::new("Invalid file format"));
    }
    let body: String = lines.collect();
    let mut tok = LogisimTokenizer::new(&body);
    let mut pending: Option<Token> = None;
    let mut pos = 0usize;
    const MAX_REPEAT: i32 = 16_777_216;

    loop {
        let t = pending.take().unwrap_or_else(|| tok.next_token());
        match t {
            Token::Eof => break,
            Token::Char(_) => {
                return Err(ImportError::new(format!(
                    "invalid token in line {}",
                    tok.line
                )));
            }
            Token::Word(v_str) => {
                let next = tok.next_token();
                if next == Token::Char('*') {
                    let rep_tok = tok.next_token();
                    let Token::Word(rep_str) = rep_tok else {
                        return Err(ImportError::new(format!(
                            "invalid token in line {}",
                            tok.line
                        )));
                    };
                    let v = decode_hex_long(&rep_str)?;
                    let reps_long = decode_radix(&v_str, 0, 10)?;
                    let reps = reps_long as i32;
                    if reps > MAX_REPEAT {
                        return Err(ImportError::new(format!(
                            "repeat count {reps} too large in line {}",
                            tok.line
                        )));
                    }
                    for _ in 0..reps.max(0) {
                        values.set(pos, v);
                        pos += 1;
                    }
                } else {
                    pending = Some(next);
                    let v = decode_hex_long(&v_str)?;
                    values.set(pos, v);
                    pos += 1;
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Intel HEX reader
// ---------------------------------------------------------------------------

/// Java `IntelHexReader.read(ByteArray)`.
pub fn read_intel_hex_str(text: &str, byte_array: &mut dyn ByteArray) -> Result<(), ImportError> {
    let mut segment: usize = 0;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || !line.starts_with(':') {
            return Err(ImportError::new("not a intel hex file"));
        }
        let hex = &line[1..];
        if hex.len() % 2 != 0 {
            return Err(ImportError::new(
                "invalid intel hex line: odd number of hex digits",
            ));
        }
        let mut data: Vec<u8> = Vec::with_capacity(hex.len() / 2);
        let bytes = hex.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let hi = (bytes[i] as char).to_digit(16);
            let lo = (bytes[i + 1] as char).to_digit(16);
            let (Some(hi), Some(lo)) = (hi, lo) else {
                return Err(ImportError::new(
                    "invalid intel hex line: invalid hex digit",
                ));
            };
            data.push(((hi << 4) | lo) as u8);
            i += 2;
        }
        if data.len() > 300 {
            return Err(ImportError::new("invalid intel hex record: too long"));
        }
        if data.len() < 5 {
            return Err(ImportError::new("not a intel hex file"));
        }
        let payload = data.len() - 5;
        if data[0] as usize != payload {
            return Err(ImportError::new("invalid record size"));
        }
        let sum: u32 = data.iter().map(|b| *b as u32).sum();
        let sum = (sum & 0xff) as u8;
        if sum != 0 {
            return Err(ImportError::new(format!(
                "wrong checksum in intel hex file: 0x{sum:x}"
            )));
        }
        match data[3] {
            0 => {
                let addr = ((data[1] as usize) << 8) + data[2] as usize;
                for (i, b) in data[4..4 + payload].iter().enumerate() {
                    let target = segment
                        .checked_add(addr)
                        .and_then(|a| a.checked_add(i))
                        .ok_or_else(|| {
                            ImportError::new("address out of range in intel hex file")
                        })?;
                    byte_array.set(target, *b);
                }
            }
            1 => {
                // EOF record: Java ignores it and keeps reading.
            }
            2 => {
                if payload != 2 {
                    return Err(ImportError::new("invalid segment address"));
                }
                segment = (((data[4] as usize) << 8) + data[5] as usize) << 4;
            }
            4 => {
                if payload != 2 {
                    return Err(ImportError::new("invalid segment address"));
                }
                segment = (((data[4] as usize) << 8) + data[5] as usize) << 16;
            }
            other => {
                return Err(ImportError::new(format!(
                    "Intel-Hex Record Type {other} not supported"
                )));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Raw binary reader
// ---------------------------------------------------------------------------

/// Java `BinReader.read(ByteArray)`.
pub fn read_bin_bytes(bytes: &[u8], byte_array: &mut dyn ByteArray) -> Result<(), ImportError> {
    for (i, b) in bytes.iter().enumerate() {
        byte_array.set(i, *b);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Importer entry points
// ---------------------------------------------------------------------------

/// Java `Importer.read(File, int, boolean)`: reads a file into a fresh
/// [`DataField`] of initial size 1024.
pub fn read_file(path: &Path, data_bits: u32, big_endian: bool) -> Result<DataField, ImportError> {
    let mut df = DataField::new(1024);
    {
        let mut values = DataFieldValueArray::new(&mut df, data_bits);
        read_file_into(path, &mut values, big_endian)?;
    }
    Ok(df)
}

/// Java `Importer.read(File, ValueArray, boolean)`.
pub fn read_file_into(
    path: &Path,
    values: &mut dyn ValueArray,
    big_endian: bool,
) -> Result<(), ImportError> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    if name.ends_with(".hex") {
        let text = std::fs::read_to_string(path)
            .map_err(|e| ImportError::new(format!("{} ({e})", path.display())))?;
        match read_logisim_str(&text, values) {
            Ok(()) => Ok(()),
            Err(_) => {
                let mut bytes = ByteArrayFromValueArray::new(values, big_endian);
                read_intel_hex_str(&text, &mut bytes)
            }
        }
    } else {
        let bytes = std::fs::read(path)
            .map_err(|e| ImportError::new(format!("{} ({e})", path.display())))?;
        let mut ba = ByteArrayFromValueArray::new(values, big_endian);
        read_bin_bytes(&bytes, &mut ba)
    }
}

// ---------------------------------------------------------------------------
// FileLocator (relative ROM/program file resolution)
// ---------------------------------------------------------------------------

/// Port of `de.neemann.digital.FileLocator` (the subset used for ROM and
/// program memory files).
#[derive(Clone, Debug, Default)]
pub struct FileLocator {
    file: Option<PathBuf>,
    filename: Option<String>,
    base_file: Option<PathBuf>,
    library_root: Option<PathBuf>,
}

impl FileLocator {
    pub fn new(file: &Path) -> Self {
        FileLocator {
            file: Some(file.to_path_buf()),
            filename: file
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_string()),
            base_file: None,
            library_root: None,
        }
    }

    pub fn from_name(filename: &str) -> Self {
        FileLocator {
            file: None,
            filename: Some(filename.to_string()),
            base_file: None,
            library_root: None,
        }
    }

    pub fn set_base_file(mut self, base_file: &Path) -> Self {
        self.base_file = Some(base_file.to_path_buf());
        self
    }

    pub fn set_library_root(mut self, root: &Path) -> Self {
        self.library_root = Some(root.to_path_buf());
        self
    }

    pub fn locate(&self) -> Option<PathBuf> {
        if let Some(f) = &self.file
            && f.exists()
        {
            return Some(f.clone());
        }
        let filename = self.filename.as_deref()?;
        if let Some(base) = &self.base_file {
            let candidate = match base.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent.join(filename),
                _ => PathBuf::from(filename),
            };
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if let Some(root) = &self.library_root {
            let mut found = Vec::new();
            let mut budget = 5000usize;
            search_files(root, filename, &mut found, &mut budget, 0);
            if found.len() == 1 {
                return Some(found.remove(0));
            }
        }
        self.file.clone()
    }
}

fn search_files(
    dir: &Path,
    filename: &str,
    found: &mut Vec<PathBuf>,
    budget: &mut usize,
    depth: usize,
) {
    if depth > 32 || *budget == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in &entries {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        if p.is_file() && p.file_name().and_then(|s| s.to_str()) == Some(filename) {
            found.push(p.clone());
            if found.len() > 1 {
                return;
            }
        }
    }
    for p in &entries {
        if p.is_dir()
            && !p
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n.starts_with('.'))
        {
            search_files(p, filename, found, budget, depth + 1);
            if found.len() > 1 {
                return;
            }
        }
    }
}

/// Resolves a ROM file path using the lookup order of Java `FileLocator`:
/// 1. the path itself (relative paths anchored at the circuit's directory),
/// 2. `<circuit dir>/<file name>` (recovers foreign absolute paths such as
///    `/home/.../rom_A.hex`),
/// 3. the anchored path (even if it does not exist, so the caller reports it).
pub fn resolve_rom_file(base_dir: Option<&Path>, path_str: &str) -> PathBuf {
    let p = Path::new(path_str);
    let anchored = if p.is_absolute() {
        p.to_path_buf()
    } else if let Some(b) = base_dir {
        b.join(p)
    } else {
        p.to_path_buf()
    };
    if anchored.is_file() {
        return anchored;
    }
    let name_part = path_str.rsplit(['/', '\\']).next().unwrap_or(path_str);
    if let Some(b) = base_dir {
        let fallback = b.join(name_part);
        if fallback.is_file() {
            return fallback;
        }
    }
    anchored
}

/// Java `ProgramMemoryLoader` file resolution + import: resolves `file_name`
/// relative to `base_file` (the `.dig` file) via [`FileLocator`] and imports
/// it with the selected bit width and endianness.
pub fn load_program_memory_file(
    base_file: Option<&Path>,
    file_name: &str,
    data_bits: u32,
    big_endian: bool,
) -> Result<DataField, ImportError> {
    let mut locator = FileLocator::new(Path::new(file_name));
    if let Some(base) = base_file {
        locator = locator.set_base_file(base);
    }
    let path = locator
        .locate()
        .ok_or_else(|| ImportError::new(format!("File not found: {file_name}")))?;
    read_file(&path, data_bits, big_endian)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex_record(addr: u16, rec_type: u8, payload: &[u8]) -> String {
        let mut bytes = vec![payload.len() as u8];
        bytes.push((addr >> 8) as u8);
        bytes.push(addr as u8);
        bytes.push(rec_type);
        bytes.extend_from_slice(payload);
        let sum: u8 = bytes.iter().fold(0u8, |a, b| a.wrapping_add(*b));
        let checksum = sum.wrapping_neg();
        let mut s = String::from(":");
        for b in bytes {
            s.push_str(&format!("{b:02X}"));
        }
        s.push_str(&format!("{checksum:02X}"));
        s
    }

    fn read_logisim(text: &str, bits: u32) -> Result<DataField, ImportError> {
        let mut df = DataField::new(1024);
        {
            let mut va = DataFieldValueArray::new(&mut df, bits);
            read_logisim_str(text, &mut va)?;
        }
        Ok(df)
    }

    fn read_intel(text: &str, bits: u32, big_endian: bool) -> Result<DataField, ImportError> {
        let mut df = DataField::new(1024);
        {
            let mut va = DataFieldValueArray::new(&mut df, bits);
            let mut ba = ByteArrayFromValueArray::new(&mut va, big_endian);
            read_intel_hex_str(text, &mut ba)?;
        }
        Ok(df)
    }

    #[test]
    fn logisim_hex_basic_and_repeats() {
        let text = "v2.0 raw\n0 1 2 3\n4*ff\n# comment\n0x10\n";
        let df = read_logisim(text, 8).unwrap();
        assert_eq!(&df.data()[..9], &[0, 1, 2, 3, 0xff, 0xff, 0xff, 0xff, 0x10]);
    }

    #[test]
    fn logisim_hex_rejects_bad_header_and_tokens() {
        let err = read_logisim("v2.0\n0 1\n", 8).unwrap_err();
        assert_eq!(err.message, "Invalid file format");
        let err = read_logisim("v2.0 raw\n0 0x\n", 8).unwrap_err();
        assert!(
            err.message.contains("not a valid number"),
            "{}",
            err.message
        );
        let err = read_logisim("v2.0 raw\n0 zz\n", 8).unwrap_err();
        assert!(
            err.message.contains("invalid token in line"),
            "{}",
            err.message
        );
        let err = read_logisim("v2.0 raw\n*\n", 8).unwrap_err();
        assert!(
            err.message.contains("invalid token in line"),
            "{}",
            err.message
        );
    }

    #[test]
    fn logisim_hex_16bit_words() {
        let df = read_logisim("v2.0 raw\n4865 6c6c 6f20 576f 726c 6421\n", 16).unwrap();
        assert_eq!(
            &df.data()[..6],
            &[0x4865, 0x6c6c, 0x6f20, 0x576f, 0x726c, 0x6421]
        );
    }

    #[test]
    fn hello_world_raw_binary_16bit_endianness() {
        let bytes = b"Hello World!";
        let mut little = DataField::new(1024);
        {
            let mut va = DataFieldValueArray::new(&mut little, 16);
            let mut ba = ByteArrayFromValueArray::new(&mut va, false);
            read_bin_bytes(bytes, &mut ba).unwrap();
        }
        assert_eq!(
            &little.data()[..6],
            &[0x6548, 0x6c6c, 0x206f, 0x6f57, 0x6c72, 0x2164]
        );
        let mut big = DataField::new(1024);
        {
            let mut va = DataFieldValueArray::new(&mut big, 16);
            let mut ba = ByteArrayFromValueArray::new(&mut va, true);
            read_bin_bytes(bytes, &mut ba).unwrap();
        }
        assert_eq!(
            &big.data()[..6],
            &[0x4865, 0x6c6c, 0x6f20, 0x576f, 0x726c, 0x6421]
        );
    }

    #[test]
    fn hello_world_intel_hex_16bit_endianness() {
        let bytes = b"Hello World!";
        let mut text = String::new();
        for (i, chunk) in bytes.chunks(8).enumerate() {
            text.push_str(&hex_record((i * 8) as u16, 0, chunk));
            text.push('\n');
        }
        text.push_str(&hex_record(0, 1, &[]));
        text.push('\n');
        let little = read_intel(&text, 16, false).unwrap();
        assert_eq!(
            &little.data()[..6],
            &[0x6548, 0x6c6c, 0x206f, 0x6f57, 0x6c72, 0x2164]
        );
        let big = read_intel(&text, 16, true).unwrap();
        assert_eq!(
            &big.data()[..6],
            &[0x4865, 0x6c6c, 0x6f20, 0x576f, 0x726c, 0x6421]
        );
    }

    #[test]
    fn intel_hex_extended_addresses_and_errors() {
        let mut text = String::new();
        text.push_str(&hex_record(0, 4, &[0x00, 0x01])); // segment = 0x10000
        text.push('\n');
        text.push_str(&hex_record(0x0010, 0, &[0xaa, 0xbb]));
        text.push('\n');
        text.push_str(&hex_record(0, 2, &[0x00, 0x02])); // segment = 0x20
        text.push('\n');
        text.push_str(&hex_record(0x0001, 0, &[0xcc]));
        text.push('\n');
        text.push_str(&hex_record(0, 1, &[]));
        text.push('\n');
        let df = read_intel(&text, 8, false).unwrap();
        assert_eq!(df.get_data_word(0x10010), 0xaa);
        assert_eq!(df.get_data_word(0x10011), 0xbb);
        assert_eq!(df.get_data_word(0x21), 0xcc);

        // checksum error
        let bad = ":0100000001FF\n";
        let err = read_intel(bad, 8, false).unwrap_err();
        assert_eq!(err.message, "wrong checksum in intel hex file: 0x1");
        // invalid record size
        let bad = ":0200000001FD\n";
        let err = read_intel(bad, 8, false).unwrap_err();
        assert_eq!(err.message, "invalid record size");
        // unsupported record type
        let bad = format!("{}\n", hex_record(0, 3, &[0x00]));
        let err = read_intel(&bad, 8, false).unwrap_err();
        assert_eq!(err.message, "Intel-Hex Record Type 3 not supported");
        // odd number of hex digits
        let err = read_intel(":010000000\n", 8, false).unwrap_err();
        assert!(err.message.contains("odd number of hex digits"));
        // not an intel hex file
        let err = read_intel("v2.0 raw\n", 8, false).unwrap_err();
        assert_eq!(err.message, "not a intel hex file");
        // invalid segment length
        let bad = format!("{}\n", hex_record(0, 4, &[0x00]));
        let err = read_intel(&bad, 8, false).unwrap_err();
        assert_eq!(err.message, "invalid segment address");
    }

    #[test]
    fn odd_byte_count_packs_remaining_byte() {
        let mut df = DataField::new(1024);
        {
            let mut va = DataFieldValueArray::new(&mut df, 16);
            let mut ba = ByteArrayFromValueArray::new(&mut va, false);
            read_bin_bytes(&[0x11, 0x22, 0x33], &mut ba).unwrap();
        }
        assert_eq!(&df.data()[..2], &[0x2211, 0x0033]);
        let mut df = DataField::new(1024);
        {
            let mut va = DataFieldValueArray::new(&mut df, 16);
            let mut ba = ByteArrayFromValueArray::new(&mut va, true);
            read_bin_bytes(&[0x11, 0x22, 0x33], &mut ba).unwrap();
        }
        assert_eq!(&df.data()[..2], &[0x1122, 0x3300]);
    }

    #[test]
    fn data_field_growth_trim_and_save() {
        let mut df = DataField::new(0);
        df.set_data(0, 0x12);
        assert_eq!(df.len(), 32);
        df.set_data(40, 0x34);
        assert_eq!(df.len(), 80);
        assert_eq!(df.get_data_word(1000), 0);
        let mut df2 = DataField::from_vec(vec![1, 2, 2, 2, 2, 0, 0]);
        assert_eq!(df2.save_to_string(), "v2.0 raw\n1\n4*2\n");
        assert_eq!(df2.len(), 5);
        let mut df3 = DataField::from_vec(vec![0x1ff, 0x100, 0]);
        df3.trim_values(2, 8);
        assert_eq!(df3.data(), &[0xff, 0x00]);
    }

    #[test]
    fn importer_selects_format_by_extension_and_falls_back() {
        let dir = std::env::temp_dir().join(format!(
            "digital_rs_importer_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let hex_path = dir.join("rom.hex");
        let mut text = String::new();
        text.push_str(&hex_record(0, 0, b"Hi"));
        text.push('\n');
        text.push_str(&hex_record(0, 1, &[]));
        text.push('\n');
        std::fs::write(&hex_path, &text).unwrap();
        let df = read_file(&hex_path, 16, false).unwrap();
        assert_eq!(df.get_data_word(0), 0x6948);

        let bin_path = dir.join("rom.bin");
        std::fs::write(&bin_path, b"Hi").unwrap();
        let df = read_file(&bin_path, 16, true).unwrap();
        assert_eq!(df.get_data_word(0), 0x4869);

        let logisim_path = dir.join("rom2.hex");
        std::fs::write(&logisim_path, "v2.0 raw\n1 2 3\n").unwrap();
        let df = read_file(&logisim_path, 8, false).unwrap();
        assert_eq!(&df.data()[..3], &[1, 2, 3]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_locator_resolves_relative_and_foreign_paths() {
        let dir = std::env::temp_dir().join(format!(
            "digital_rs_locator_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let dig = dir.join("main.dig");
        std::fs::write(&dig, "<circuit/>").unwrap();
        let rom = dir.join("rom.hex");
        std::fs::write(&rom, "v2.0 raw\n42\n").unwrap();

        let located = FileLocator::new(Path::new("/home/someone/rom.hex"))
            .set_base_file(&dig)
            .locate()
            .unwrap();
        assert_eq!(located, rom);
        let located = FileLocator::from_name("rom.hex")
            .set_base_file(&dig)
            .locate()
            .unwrap();
        assert_eq!(located, rom);
        let df = load_program_memory_file(Some(&dig), "/home/someone/rom.hex", 8, false).unwrap();
        assert_eq!(df.get_data_word(0), 0x42);
        assert_eq!(resolve_rom_file(Some(&dir), "/home/someone/rom.hex"), rom);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multi_value_array_interleaves_words() {
        let mut a = DataField::new(0);
        let mut b = DataField::new(0);
        {
            let va = DataFieldValueArray::new(&mut a, 8);
            let vb = DataFieldValueArray::new(&mut b, 8);
            let mut multi = MultiValueArray::new(vec![Box::new(va), Box::new(vb)]).unwrap();
            for i in 0..6u64 {
                multi.set(i as usize, i + 1);
            }
            assert_eq!(multi.get(0), 1);
            assert_eq!(multi.get(1), 2);
            assert_eq!(multi.get(4), 5);
            assert_eq!(multi.get(5), 6);
        }
        assert_eq!(&a.data()[..3], &[1, 3, 5]);
        assert_eq!(&b.data()[..3], &[2, 4, 6]);
    }
}
