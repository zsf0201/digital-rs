//! Typed values, number formats and column formatting for data tables
//! (port of `de.neemann.digital.data.Value`, `core.IntFormat` and
//! `data.ValueTable.ColumnInfo`).

use crate::bits::{self, Value, to_short_hex};

/// The kind of a table cell (Java `data.Value.Type`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DataValueKind {
    #[default]
    Normal,
    /// `X` (don't care in a test vector)
    DontCare,
    /// `Z` (high impedance)
    HighZ,
    /// `C` (clock column)
    Clock,
}

/// One typed value stored in a [`crate::ValueTable`] row
/// (Java `de.neemann.digital.data.Value`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DataValue {
    value: u64,
    kind: DataValueKind,
}

impl DataValue {
    pub const fn normal(value: u64) -> Self {
        Self {
            value,
            kind: DataValueKind::Normal,
        }
    }

    pub const fn high_z() -> Self {
        Self {
            value: 0,
            kind: DataValueKind::HighZ,
        }
    }

    pub const fn dont_care() -> Self {
        Self {
            value: 0,
            kind: DataValueKind::DontCare,
        }
    }

    pub const fn clock() -> Self {
        Self {
            value: 1,
            kind: DataValueKind::Clock,
        }
    }

    /// Creates a value from a simulation [`Value`] (Java
    /// `new Value(ObservableValue)`): any high-Z bit marks the cell as high-Z.
    pub fn from_value(value: Value) -> Self {
        if value.is_high_z() {
            Self::high_z()
        } else {
            Self::normal(value.value())
        }
    }

    /// Creates a value from a recorded cell (value + high-Z mask + width).
    pub fn from_parts(value: u64, high_z: u64, bits: u32) -> Self {
        Self::from_value(Value::from_parts(value, high_z, bits))
    }

    /// Java `new Value(String)`: `X`, `Z`, `C` or a number decoded with
    /// [`crate::bits::decode`].
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        let upper = trimmed.to_ascii_uppercase();
        match upper.as_str() {
            "X" => return Some(Self::dont_care()),
            "Z" => return Some(Self::high_z()),
            "C" => return Some(Self::clock()),
            _ => {}
        }
        if let Ok(value) = bits::decode(trimmed) {
            return Some(Self::normal(value));
        }
        // `IntFormat.toShortHex` omits the `0x` prefix when the value contains
        // A-F; accept such strings as hexadecimal as well.
        if trimmed.chars().all(|c| c.is_ascii_hexdigit())
            && let Ok(value) = u64::from_str_radix(trimmed, 16)
        {
            return Some(Self::normal(value));
        }
        None
    }

    pub const fn kind(&self) -> DataValueKind {
        self.kind
    }

    pub const fn value(&self) -> u64 {
        self.value
    }

    pub const fn is_high_z(&self) -> bool {
        matches!(self.kind, DataValueKind::HighZ)
    }

    /// Java `Value.toString`: `Z` / `X` / `C` or `IntFormat.toShortHex`.
    pub fn format(&self) -> String {
        match self.kind {
            DataValueKind::HighZ => "Z".to_string(),
            DataValueKind::DontCare => "X".to_string(),
            DataValueKind::Clock => "C".to_string(),
            DataValueKind::Normal => to_short_hex(self.value),
        }
    }
}

impl std::fmt::Display for DataValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.format())
    }
}

/// Number formats for table columns and signal readouts (subset of Java
/// `core.IntFormat` used by `ValueTable.ColumnInfo`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ValueFormat {
    /// Java `IntFormat.def`: short hex for display, decimal/`0x` for edit.
    #[default]
    Default,
    Dec,
    DecSigned,
    Hex,
    Bin,
    Oct,
    Ascii,
}

impl ValueFormat {
    /// Java `ValueFormatter.formatToEdit` (used by `ValueTable.ColumnInfo`).
    pub fn format_to_edit(&self, value: u64, bits: u32) -> String {
        let bits = bits.clamp(1, 64);
        match self {
            ValueFormat::Default => {
                if value < 10 {
                    value.to_string()
                } else {
                    format!("0x{}", hex_digits(value))
                }
            }
            ValueFormat::Dec => value.to_string(),
            ValueFormat::DecSigned => Value::new(value, bits).value_signed().to_string(),
            ValueFormat::Hex => {
                let digits = (bits as usize).div_ceil(4);
                format!("0x{:0width$X}", value & bits::mask(bits), width = digits)
            }
            ValueFormat::Bin => {
                let digits = bits as usize;
                format!("0b{:0width$b}", value & bits::mask(bits), width = digits)
            }
            ValueFormat::Oct => {
                let digits = (bits as usize).div_ceil(3);
                format!("0{:0width$o}", value & bits::mask(bits), width = digits)
            }
            ValueFormat::Ascii => {
                let c = char::from_u32((value & 0xFFFF) as u32).unwrap_or('\u{FFFD}');
                format!("'{c}'")
            }
        }
    }

    /// Java `ValueFormatter.formatToView`.
    pub fn format_to_view(&self, value: u64, bits: u32) -> String {
        match self {
            ValueFormat::Default => to_short_hex(value),
            _ => self.format_to_edit(value, bits),
        }
    }
}

fn hex_digits(value: u64) -> String {
    if value == 0 {
        return "0".to_string();
    }
    let mut v = value;
    let mut buf = [0u8; 16];
    let mut p = 16usize;
    while v != 0 {
        let d = (v & 0xf) as usize;
        p -= 1;
        buf[p] = bits::DIGITS[d];
        v >>= 4;
    }
    String::from_utf8_lossy(&buf[p..]).into_owned()
}

/// Column formatting information (Java `ValueTable.ColumnInfo`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnInfo {
    bits: u32,
    format: ValueFormat,
}

impl ColumnInfo {
    /// Mirrors Java `ColumnInfo(ValueFormatter format, int bits)`:
    /// `None` selects hexadecimal; `Default` switches to hexadecimal for
    /// widths above 3 bits.
    pub fn new(format: Option<ValueFormat>, bits: u32) -> Self {
        let format = match format {
            None => ValueFormat::Hex,
            Some(ValueFormat::Default) if bits > 3 => ValueFormat::Hex,
            Some(f) => f,
        };
        Self { bits, format }
    }

    pub fn bits(&self) -> u32 {
        self.bits
    }

    pub fn format(&self) -> ValueFormat {
        self.format
    }

    /// Formats one cell: `Z`/`X`/`C` keep their type, normal values use the
    /// configured number format.
    pub fn format_value(&self, value: DataValue) -> String {
        match value.kind() {
            DataValueKind::HighZ => "Z".to_string(),
            DataValueKind::DontCare => "X".to_string(),
            DataValueKind::Clock => "C".to_string(),
            DataValueKind::Normal => self.format.format_to_edit(value.value(), self.bits),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_value_parse_and_format() {
        assert_eq!(DataValue::parse("X"), Some(DataValue::dont_care()));
        assert_eq!(DataValue::parse(" z "), Some(DataValue::high_z()));
        assert_eq!(DataValue::parse("C"), Some(DataValue::clock()));
        assert_eq!(DataValue::parse("0x1F"), Some(DataValue::normal(31)));
        assert_eq!(DataValue::parse("AB"), Some(DataValue::normal(0xAB)));
        assert_eq!(DataValue::parse("10"), Some(DataValue::normal(10)));
        assert_eq!(DataValue::parse("E: 0 / F: 1"), None);
        assert_eq!(DataValue::normal(0xAB).format(), "AB");
        assert_eq!(DataValue::high_z().format(), "Z");
    }

    #[test]
    fn value_formats_match_int_format() {
        assert_eq!(ValueFormat::Default.format_to_edit(5, 4), "5");
        assert_eq!(ValueFormat::Default.format_to_edit(10, 4), "0xA");
        assert_eq!(ValueFormat::Hex.format_to_edit(0x1F, 8), "0x1F");
        assert_eq!(ValueFormat::Hex.format_to_edit(0x1F, 4), "0xF");
        assert_eq!(ValueFormat::Bin.format_to_edit(5, 4), "0b0101");
        assert_eq!(ValueFormat::Oct.format_to_edit(8, 6), "010");
        assert_eq!(ValueFormat::DecSigned.format_to_edit(0xF, 4), "-1");
        assert_eq!(ValueFormat::Ascii.format_to_edit(65, 8), "'A'");
    }

    #[test]
    fn column_info_defaults_to_hex() {
        assert_eq!(ColumnInfo::new(None, 8).format(), ValueFormat::Hex);
        assert_eq!(
            ColumnInfo::new(Some(ValueFormat::Default), 8).format(),
            ValueFormat::Hex
        );
        assert_eq!(
            ColumnInfo::new(Some(ValueFormat::Default), 2).format(),
            ValueFormat::Default
        );
        let info = ColumnInfo::new(Some(ValueFormat::Dec), 8);
        assert_eq!(info.format_value(DataValue::normal(42)), "42");
        assert_eq!(info.format_value(DataValue::high_z()), "Z");
        assert_eq!(info.format_value(DataValue::dont_care()), "X");
        assert_eq!(info.format_value(DataValue::clock()), "C");
    }
}
