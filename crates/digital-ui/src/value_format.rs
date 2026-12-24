//! Number formatting (I18N-07): a faithful port of the original
//! `de.neemann.digital.core.IntFormat` and `ValueFormatter`.
//!
//! Supported formats: default (short hex), decimal (unsigned/signed), hex,
//! binary, octal, ASCII, fixed point (unsigned/signed, configurable fractional
//! bits) and IEEE-754 floating point (32/64 bit). Java-specific details are
//! preserved on purpose: `Double.toString`/`Float.toString` layout, `''`
//! quoting is irrelevant here, `Math.round` semantics, `strLen` widths,
//! `dragValue` clamping (including the 64-bit unsigned quirk) and the
//! separator positions used by the data editor.

use serde::{Deserialize, Serialize};

use digital_core::bits::{self, Value};

/// Port of `de.neemann.digital.core.ValueFormatter`.
pub trait ValueFormatter {
    /// Formats the value for display.
    fn format_to_view(&self, value: &Value) -> String;

    /// Formats the value so that `Bits.decode` can parse it back.
    fn format_to_edit(&self, value: &Value) -> String;

    /// Number of characters needed to format a value with `bits` bits.
    fn str_len(&self, bits: u32) -> i32;

    /// True if the formatter is suitable for addresses in a hex editor table.
    fn is_suited_for_addresses(&self) -> bool;

    /// Moves the value by `inc` (between -1 and 1), clamped to the bit width.
    fn drag_value(&self, initial: i64, bits: u32, inc: f64) -> i64;

    /// True if a separator should be drawn in front of `bit`.
    fn is_separator_in_front_of(&self, _bits: u32, _bit: u32) -> bool {
        false
    }
}

/// Element attributes that influence formatting (`Keys.FIXED_POINT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatOptions {
    /// Number of fractional binary digits for fixed-point formats.
    pub fixed_point: u32,
}

impl Default for FormatOptions {
    fn default() -> Self {
        // Keys.FIXED_POINT default is 4 (min 1, max 64).
        FormatOptions { fixed_point: 4 }
    }
}

/// Port of `de.neemann.digital.core.IntFormat`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IntFormat {
    #[default]
    Def,
    Dec,
    DecSigned,
    Hex,
    Bin,
    Oct,
    Ascii,
    Fixed,
    FixedSigned,
    Floating,
}

impl IntFormat {
    pub const ALL: [IntFormat; 10] = [
        IntFormat::Def,
        IntFormat::Dec,
        IntFormat::DecSigned,
        IntFormat::Hex,
        IntFormat::Bin,
        IntFormat::Oct,
        IntFormat::Ascii,
        IntFormat::Fixed,
        IntFormat::FixedSigned,
        IntFormat::Floating,
    ];

    /// Java enum name (`def`, `dec`, `decSigned`, `hex`, `bin`, `oct`,
    /// `ascii`, `fixed`, `fixedSigned`, `floating`).
    pub fn as_id(self) -> &'static str {
        match self {
            IntFormat::Def => "def",
            IntFormat::Dec => "dec",
            IntFormat::DecSigned => "decSigned",
            IntFormat::Hex => "hex",
            IntFormat::Bin => "bin",
            IntFormat::Oct => "oct",
            IntFormat::Ascii => "ascii",
            IntFormat::Fixed => "fixed",
            IntFormat::FixedSigned => "fixedSigned",
            IntFormat::Floating => "floating",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_id() == id)
    }

    /// True if the format depends on element attributes (`fixedPoint`).
    pub fn depends_on_attributes(self) -> bool {
        matches!(self, IntFormat::Fixed | IntFormat::FixedSigned)
    }

    /// Creates a formatter for this format (`IntFormat.createFormatter`).
    pub fn create_formatter(self, options: FormatOptions) -> Formatter {
        match self {
            IntFormat::Def => Formatter::Default,
            IntFormat::Dec => Formatter::Decimal { signed: false },
            IntFormat::DecSigned => Formatter::Decimal { signed: true },
            IntFormat::Hex => Formatter::Hex,
            IntFormat::Bin => Formatter::Binary,
            IntFormat::Oct => Formatter::Octal,
            IntFormat::Ascii => Formatter::Ascii,
            IntFormat::Fixed => Formatter::FixedPoint {
                fixed_point: options.fixed_point,
                signed: false,
            },
            IntFormat::FixedSigned => Formatter::FixedPoint {
                fixed_point: options.fixed_point,
                signed: true,
            },
            IntFormat::Floating => Formatter::Float,
        }
    }

    /// Convenience wrapper using the default attributes (`fixedPoint = 4`).
    pub fn formatter(self) -> Formatter {
        self.create_formatter(FormatOptions::default())
    }
}

/// The default formatter (`IntFormat.DEFAULT_FORMATTER`).
pub const DEFAULT_FORMATTER: Formatter = Formatter::Default;
/// The hexadecimal formatter (`IntFormat.HEX_FORMATTER`).
pub const HEX_FORMATTER: Formatter = Formatter::Hex;

/// Concrete formatter instances; implements [`ValueFormatter`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formatter {
    Default,
    Decimal { signed: bool },
    Hex,
    Binary,
    Octal,
    Ascii,
    FixedPoint { fixed_point: u32, signed: bool },
    Float,
}

/// Java `IntFormat.toShortHex(long)`: 0 -> "0"; values containing A-F or a
/// single digit omit the `0x` prefix; otherwise `0x…`.
pub fn to_short_hex(value: i64) -> String {
    bits::to_short_hex(value as u64)
}

fn to_short_hex_omit_prefix(value: u64) -> String {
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
    std::str::from_utf8(&buf[p..]).unwrap_or("0").to_string()
}

fn java_round(x: f64) -> i64 {
    if x.is_nan() {
        0
    } else if x >= i64::MAX as f64 {
        i64::MAX
    } else if x <= i64::MIN as f64 {
        i64::MIN
    } else {
        (x + 0.5).floor() as i64
    }
}

fn java_signum(x: f64) -> f64 {
    if x.is_nan() {
        f64::NAN
    } else if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

fn drag_value_signed(initial: i64, bits: u32, inc: f64, signed: bool) -> i64 {
    let (min, max, initial) = if signed {
        let mask = bits::mask(bits) as i64;
        let signed_flag = bits::signed_flag_mask(bits) as i64;
        let mut init = initial;
        if (init & signed_flag) != 0 {
            init |= !mask;
        }
        let max = (bits::mask(bits) >> 1) as i64;
        let min = -max - 1;
        (min, max, init)
    } else {
        (0i64, bits::mask(bits) as i64, initial)
    };
    let moved = initial.wrapping_add(java_round(max as f64 * inc));
    moved.min(max).max(min)
}

fn dec_str_len(bits: i32) -> i32 {
    if bits == 64 {
        20
    } else if bits == 63 {
        19
    } else {
        let shifted = 1i64.wrapping_shl(bits as u32);
        let ceil = (shifted as f64).log10().ceil();
        if ceil.is_nan() {
            0
        } else if ceil >= i32::MAX as f64 {
            i32::MAX
        } else if ceil <= i32::MIN as f64 {
            i32::MIN
        } else {
            ceil as i32
        }
    }
}

/// `ValueFormatterFixedPoint.TABLE` (64 entries, indexed by fractional bits).
const FIXED_POINT_TABLE: [i32; 64] = [
    0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 14, 15, 16, 17, 17, 18, 19, 19, 20, 20, 20, 20,
    20, 20, 20, 20, 20, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21,
    21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 21, 22,
];

fn fixed_point_divisor(fixed_point: u32) -> f64 {
    bits::bits_up(1, fixed_point) as f64
}

fn hex_format(value: &Value) -> String {
    let bits = value.bits();
    let num_chars = ((bits as i32 - 1) / 4 + 1).max(1) as u32;
    let mut out = String::with_capacity(num_chars as usize + 2);
    out.push_str("0x");
    let v = value.value();
    for i in (0..num_chars).rev() {
        let shift = i * 4;
        let digit = if shift >= 64 {
            0
        } else {
            ((v >> shift) & 0xf) as usize
        };
        out.push(bits::DIGITS[digit] as char);
    }
    out
}

fn octal_format(value: &Value) -> String {
    let bits = value.bits();
    let num_chars = ((bits as i32 - 1) / 3 + 1).max(1) as u32;
    let mut out = String::with_capacity(num_chars as usize + 1);
    out.push('0');
    let v = value.value();
    for i in (0..num_chars).rev() {
        let shift = i * 3;
        let digit = if shift >= 64 {
            0
        } else {
            ((v >> shift) & 0x7) as usize
        };
        out.push(bits::DIGITS[digit] as char);
    }
    out
}

fn binary_format(value: &Value) -> String {
    let bits = value.bits();
    let mut out = String::with_capacity(bits as usize + 2);
    out.push_str("0b");
    let v = value.value();
    for i in (0..bits).rev() {
        out.push(if (v >> i) & 1 != 0 { '1' } else { '0' });
    }
    out
}

fn ascii_format(value: &Value) -> String {
    let code = (value.value() & 0xFFFF) as u32;
    let ch = char::from_u32(code).unwrap_or('?');
    format!("'{ch}'")
}

fn decimal_format(value: &Value, signed: bool) -> String {
    if signed {
        value.value_signed().to_string()
    } else {
        value.value().to_string()
    }
}

fn fixed_point_format(value: &Value, fixed_point: u32, signed: bool) -> String {
    let divisor = fixed_point_divisor(fixed_point);
    let raw = if signed {
        value.value_signed() as f64
    } else {
        value.value() as f64
    };
    java_double_to_string(raw / divisor)
}

fn float_format_to_view(value: &Value) -> String {
    match value.bits() {
        32 => java_float_to_string(f32::from_bits(value.value() as u32)),
        64 => java_double_to_string(f64::from_bits(value.value())),
        _ => hex_format(value),
    }
}

fn float_format_to_edit(value: &Value) -> String {
    match value.bits() {
        32 => {
            let f = f32::from_bits(value.value() as u32);
            if f.is_finite() {
                java_float_to_string(f)
            } else {
                hex_format(value)
            }
        }
        64 => {
            let d = f64::from_bits(value.value());
            if d.is_finite() {
                format!("{}d", java_double_to_string(d))
            } else {
                hex_format(value)
            }
        }
        _ => hex_format(value),
    }
}

fn float_str_len(bits: u32) -> i32 {
    match bits {
        32 => java_float_to_string(-std::f32::consts::PI).chars().count() as i32,
        64 => java_double_to_string(-std::f64::consts::PI).chars().count() as i32,
        _ => (bits as i32 - 1) / 4 + 3,
    }
}

fn float_drag_value(initial_int: i64, bits: u32, inc: f64) -> i64 {
    let mut initial = match bits {
        32 => f32::from_bits(initial_int as u32) as f64,
        64 => f64::from_bits(initial_int as u64),
        _ => return drag_value_signed(initial_int, bits, inc, false),
    };
    if !initial.is_finite() {
        initial = 0.0;
    }
    let fac = (inc.abs() * 15.0).exp() / 1000.0;
    let base = if initial == 0.0 { 1.0 } else { initial.abs() };
    let delta = base * fac * java_signum(inc);
    let exp = 10f64.powf(delta.abs().log10().floor());
    let val = java_round((initial + delta) / exp) as f64 * exp;
    if bits == 32 {
        java_float_to_int_bits(val as f32) as i64
    } else {
        java_double_to_long_bits(val) as i64
    }
}

fn float_separator(bits: u32, bit: u32) -> bool {
    match bits {
        32 => bit == 31 || bit == 23,
        64 => bit == 63 || bit == 52,
        _ => bit.is_multiple_of(4),
    }
}

impl ValueFormatter for Formatter {
    fn format_to_view(&self, value: &Value) -> String {
        match *self {
            Formatter::Default => {
                if value.is_high_z() {
                    value.format()
                } else {
                    to_short_hex(value.value() as i64)
                }
            }
            Formatter::Decimal { signed } => {
                if value.is_high_z() {
                    value.format()
                } else {
                    decimal_format(value, signed)
                }
            }
            Formatter::Hex => {
                if value.is_high_z() {
                    value.format()
                } else {
                    hex_format(value)
                }
            }
            Formatter::Binary => {
                if value.is_high_z() {
                    value.format()
                } else {
                    binary_format(value)
                }
            }
            Formatter::Octal => {
                if value.is_high_z() {
                    value.format()
                } else {
                    octal_format(value)
                }
            }
            Formatter::Ascii => {
                if value.is_high_z() {
                    value.format()
                } else {
                    ascii_format(value)
                }
            }
            Formatter::FixedPoint {
                fixed_point,
                signed,
            } => {
                if value.is_high_z() {
                    value.format()
                } else {
                    fixed_point_format(value, fixed_point, signed)
                }
            }
            Formatter::Float => {
                if value.is_high_z() {
                    value.format()
                } else {
                    float_format_to_view(value)
                }
            }
        }
    }

    fn format_to_edit(&self, value: &Value) -> String {
        if value.is_high_z() {
            return "Z".to_string();
        }
        match *self {
            Formatter::Default => {
                let v = value.value();
                if v < 10 {
                    v.to_string()
                } else {
                    format!("0x{}", to_short_hex_omit_prefix(v))
                }
            }
            Formatter::Decimal { signed } => decimal_format(value, signed),
            Formatter::Hex => hex_format(value),
            Formatter::Binary => binary_format(value),
            Formatter::Octal => octal_format(value),
            Formatter::Ascii => ascii_format(value),
            Formatter::FixedPoint {
                fixed_point,
                signed,
            } => format!(
                "{}:{}",
                fixed_point_format(value, fixed_point, signed),
                fixed_point
            ),
            Formatter::Float => float_format_to_edit(value),
        }
    }

    fn str_len(&self, bits: u32) -> i32 {
        match *self {
            Formatter::Default | Formatter::Hex => (bits as i32 - 1) / 4 + 3,
            Formatter::Decimal { signed } => {
                if signed {
                    dec_str_len(bits as i32 - 1) + 1
                } else {
                    dec_str_len(bits as i32)
                }
            }
            Formatter::Binary => bits as i32 + 2,
            Formatter::Octal => (bits as i32 - 1) / 3 + 3,
            Formatter::Ascii => 3,
            Formatter::FixedPoint { fixed_point, .. } => {
                let fp = (fixed_point as usize).min(FIXED_POINT_TABLE.len() - 1);
                dec_str_len((bits as i32 - fp as i32).max(1)) + FIXED_POINT_TABLE[fp]
            }
            Formatter::Float => float_str_len(bits),
        }
    }

    fn is_suited_for_addresses(&self) -> bool {
        matches!(
            self,
            Formatter::Decimal { .. } | Formatter::Hex | Formatter::Octal
        )
    }

    fn drag_value(&self, initial: i64, bits: u32, inc: f64) -> i64 {
        match *self {
            Formatter::Default
            | Formatter::Hex
            | Formatter::Binary
            | Formatter::Octal
            | Formatter::Ascii => drag_value_signed(initial, bits, inc, false),
            Formatter::Decimal { signed } => drag_value_signed(initial, bits, inc, signed),
            Formatter::FixedPoint { signed, .. } => drag_value_signed(initial, bits, inc, signed),
            Formatter::Float => float_drag_value(initial, bits, inc),
        }
    }

    fn is_separator_in_front_of(&self, bits: u32, bit: u32) -> bool {
        match *self {
            Formatter::Default | Formatter::Hex => bit.is_multiple_of(4),
            Formatter::Octal => bit.is_multiple_of(3),
            Formatter::FixedPoint { fixed_point, .. } => bit == fixed_point,
            Formatter::Float => float_separator(bits, bit),
            Formatter::Decimal { .. } | Formatter::Binary | Formatter::Ascii => false,
        }
    }
}

// ---------------------------------------------------------------------------
// Java-compatible Float.toString / Double.toString
// ---------------------------------------------------------------------------

/// Canonicalises NaN like Java `Float.floatToIntBits` (0x7fc00000).
pub fn java_float_to_int_bits(f: f32) -> u32 {
    if f.is_nan() { 0x7fc0_0000 } else { f.to_bits() }
}

/// Canonicalises NaN like Java `Double.doubleToLongBits`
/// (0x7ff8000000000000).
pub fn java_double_to_long_bits(d: f64) -> u64 {
    if d.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        d.to_bits()
    }
}

fn format_java_decimal(digits: &str, exp: i32, neg: bool) -> String {
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if (-3..7).contains(&exp) {
        if exp >= 0 {
            let int_len = (exp + 1) as usize;
            if digits.len() <= int_len {
                out.push_str(digits);
                for _ in 0..(int_len - digits.len()) {
                    out.push('0');
                }
                out.push_str(".0");
            } else {
                out.push_str(&digits[..int_len]);
                out.push('.');
                out.push_str(&digits[int_len..]);
            }
        } else {
            let mut frac = digits;
            while frac.len() > 1 && frac.ends_with('0') {
                frac = &frac[..frac.len() - 1];
            }
            out.push_str("0.");
            for _ in 0..(-exp - 1) {
                out.push('0');
            }
            out.push_str(frac);
        }
    } else {
        out.push_str(&digits[..1]);
        out.push('.');
        if digits.len() > 1 {
            out.push_str(&digits[1..]);
        } else {
            out.push('0');
        }
        out.push('E');
        out.push_str(&exp.to_string());
    }
    out
}

/// Java's `Double.toString` / `Float.toString` print the shortest decimal
/// that round-trips, with at least two significant digits and round-half-even
/// ties (Schubfach).  Rust's `{:e}` also produces a shortest round-trip form,
/// but may use a single digit or round exact ties away from even; formatting
/// with explicit precision uses the same round-half-even rule, so we search
/// from the shortest length upward for the first representation that parses
/// back to the original value.
fn java_digits_f64(abs: f64) -> (String, i32) {
    let shortest = format!("{abs:e}");
    let (mant, exp) = shortest.split_once('e').expect("scientific format");
    let exp: i32 = exp.parse().expect("exponent");
    let p0 = mant.chars().filter(|c| c.is_ascii_digit()).count().max(2);
    for p in p0..=17 {
        let s = format!("{:.*e}", p - 1, abs);
        if let Ok(parsed) = s.parse::<f64>()
            && parsed == abs
        {
            let (m, e) = s.split_once('e').expect("scientific format");
            let e: i32 = e.parse().expect("exponent");
            let digits: String = m.chars().filter(|c| c.is_ascii_digit()).collect();
            return (digits, e);
        }
    }
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    (digits, exp)
}

fn java_digits_f32(abs: f32) -> (String, i32) {
    let shortest = format!("{abs:e}");
    let (mant, exp) = shortest.split_once('e').expect("scientific format");
    let exp: i32 = exp.parse().expect("exponent");
    let p0 = mant.chars().filter(|c| c.is_ascii_digit()).count().max(2);
    for p in p0..=9 {
        let s = format!("{:.*e}", p - 1, abs);
        if let Ok(parsed) = s.parse::<f32>()
            && parsed == abs
        {
            let (m, e) = s.split_once('e').expect("scientific format");
            let e: i32 = e.parse().expect("exponent");
            let digits: String = m.chars().filter(|c| c.is_ascii_digit()).collect();
            return (digits, e);
        }
    }
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    (digits, exp)
}

/// Java `Double.toString(double)` (shortest round-trip representation with
/// Java's plain/scientific thresholds and at least one fractional digit).
pub fn java_double_to_string(d: f64) -> String {
    if d.is_nan() {
        return "NaN".to_string();
    }
    if d.is_infinite() {
        return if d > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    if d == 0.0 {
        return if d.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    let neg = d < 0.0;
    let (digits, exp) = java_digits_f64(d.abs());
    format_java_decimal(&digits, exp, neg)
}

/// Java `Float.toString(float)`.
pub fn java_float_to_string(f: f32) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        };
    }
    if f == 0.0 {
        return if f.is_sign_negative() {
            "-0.0".to_string()
        } else {
            "0.0".to_string()
        };
    }
    let neg = f < 0.0;
    let (digits, exp) = java_digits_f32(f.abs());
    format_java_decimal(&digits, exp, neg)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(value: u64, bits: u32) -> Value {
        Value::new(value, bits)
    }

    #[test]
    fn int_format_ids_and_attribute_dependency() {
        assert_eq!(IntFormat::ALL.len(), 10);
        for f in IntFormat::ALL {
            assert_eq!(IntFormat::from_id(f.as_id()), Some(f));
            assert_eq!(
                f.depends_on_attributes(),
                matches!(f, IntFormat::Fixed | IntFormat::FixedSigned)
            );
        }
        assert_eq!(IntFormat::default(), IntFormat::Def);
        assert_eq!(IntFormat::DecSigned.as_id(), "decSigned");
        assert_eq!(IntFormat::FixedSigned.as_id(), "fixedSigned");
        assert_eq!(IntFormat::from_id("nope"), None);
        // serde names match the Java enum names used in .dig files.
        assert_eq!(
            serde_json::to_string(&IntFormat::DecSigned).unwrap(),
            "\"decSigned\""
        );
        assert_eq!(
            serde_json::from_str::<IntFormat>("\"fixedSigned\"").unwrap(),
            IntFormat::FixedSigned
        );
        assert_eq!(FormatOptions::default().fixed_point, 4);
    }

    #[test]
    fn default_formatter_matches_java() {
        let f = IntFormat::Def.formatter();
        assert_eq!(f.format_to_view(&v(0, 4)), "0");
        assert_eq!(f.format_to_view(&v(9, 4)), "9");
        assert_eq!(f.format_to_view(&v(10, 4)), "A");
        assert_eq!(f.format_to_view(&v(0x10, 8)), "0x10");
        assert_eq!(f.format_to_view(&v(0xab, 8)), "AB");
        assert_eq!(f.format_to_edit(&v(0, 4)), "0");
        assert_eq!(f.format_to_edit(&v(9, 4)), "9");
        assert_eq!(f.format_to_edit(&v(10, 4)), "0xA");
        assert_eq!(f.format_to_edit(&v(0x10, 8)), "0x10");
        assert_eq!(f.format_to_edit(&v(0xab, 8)), "0xAB");
        let z = Value::all_high_z(4);
        assert_eq!(f.format_to_view(&z), "Z");
        assert_eq!(f.format_to_edit(&z), "Z");
        let partial = Value::from_parts(0b1010, 0b0100, 4);
        assert_eq!(f.format_to_view(&partial), "1z10");
        assert_eq!(f.format_to_edit(&partial), "Z");
        assert_eq!(f.str_len(1), 3);
        assert_eq!(f.str_len(4), 3);
        assert_eq!(f.str_len(8), 4);
        assert_eq!(f.str_len(64), 18);
        assert!(!f.is_suited_for_addresses());
        assert!(f.is_separator_in_front_of(8, 0));
        assert!(f.is_separator_in_front_of(8, 4));
        assert!(!f.is_separator_in_front_of(8, 3));
        assert_eq!(to_short_hex(0), "0");
        assert_eq!(to_short_hex(0x1a), "1A");
        assert_eq!(to_short_hex(0x10), "0x10");
    }

    #[test]
    fn hex_binary_octal_ascii_formatters() {
        let hex = IntFormat::Hex.formatter();
        assert_eq!(hex.format_to_view(&v(0x1a, 8)), "0x1A");
        assert_eq!(hex.format_to_view(&v(0xa, 4)), "0xA");
        assert_eq!(hex.format_to_view(&v(1, 1)), "0x1");
        assert_eq!(hex.format_to_view(&v(0, 0)), "0x0");
        assert_eq!(hex.format_to_edit(&v(0x1a, 8)), "0x1A");
        assert_eq!(hex.format_to_edit(&Value::all_high_z(8)), "Z");
        assert_eq!(hex.str_len(8), 4);
        assert_eq!(hex.str_len(64), 18);
        assert!(hex.is_suited_for_addresses());
        assert!(hex.is_separator_in_front_of(8, 4));

        let bin = IntFormat::Bin.formatter();
        assert_eq!(bin.format_to_view(&v(0b1010, 4)), "0b1010");
        assert_eq!(bin.format_to_view(&v(1, 1)), "0b1");
        assert_eq!(bin.format_to_edit(&v(0b1010, 4)), "0b1010");
        assert_eq!(bin.str_len(4), 6);
        assert!(!bin.is_suited_for_addresses());
        assert!(!bin.is_separator_in_front_of(4, 2));

        let oct = IntFormat::Oct.formatter();
        assert_eq!(oct.format_to_view(&v(0o17, 6)), "017");
        assert_eq!(oct.format_to_view(&v(0, 3)), "00");
        assert_eq!(oct.format_to_edit(&v(0o17, 6)), "017");
        assert_eq!(oct.str_len(6), 4);
        assert!(oct.is_suited_for_addresses());
        assert!(oct.is_separator_in_front_of(6, 3));

        let ascii = IntFormat::Ascii.formatter();
        assert_eq!(ascii.format_to_view(&v(65, 8)), "'A'");
        assert_eq!(ascii.format_to_edit(&v(65, 8)), "'A'");
        assert_eq!(ascii.str_len(8), 3);
        assert!(!ascii.is_suited_for_addresses());
    }

    #[test]
    fn decimal_signed_and_unsigned() {
        let dec = IntFormat::Dec.formatter();
        let decs = IntFormat::DecSigned.formatter();
        assert_eq!(dec.format_to_view(&v(0xff, 8)), "255");
        assert_eq!(decs.format_to_view(&v(0xff, 8)), "-1");
        assert_eq!(decs.format_to_view(&v(0x80, 8)), "-128");
        assert_eq!(decs.format_to_view(&v(0x7f, 8)), "127");
        assert_eq!(dec.format_to_edit(&v(0xff, 8)), "255");
        assert_eq!(decs.format_to_edit(&v(0xff, 8)), "-1");
        assert_eq!(dec.format_to_view(&v(u64::MAX, 64)), "18446744073709551615");
        assert_eq!(decs.format_to_view(&v(u64::MAX, 64)), "-1");
        assert_eq!(
            decs.format_to_view(&v(1u64 << 63, 64)),
            "-9223372036854775808"
        );
        assert_eq!(dec.str_len(8), 3);
        assert_eq!(decs.str_len(8), 4);
        assert_eq!(dec.str_len(64), 20);
        assert_eq!(decs.str_len(64), 20);
        assert_eq!(dec.str_len(63), 19);
        assert!(dec.is_suited_for_addresses());
        assert!(decs.is_suited_for_addresses());
        assert!(!dec.is_separator_in_front_of(8, 4));
    }

    #[test]
    fn fixed_point_formatter() {
        let opts = FormatOptions { fixed_point: 4 };
        let fixed = IntFormat::Fixed.create_formatter(opts);
        let fixed_s = IntFormat::FixedSigned.create_formatter(opts);
        assert_eq!(fixed.format_to_view(&v(0x18, 8)), "1.5");
        assert_eq!(fixed.format_to_edit(&v(0x18, 8)), "1.5:4");
        assert_eq!(fixed_s.format_to_view(&v(0xf8, 8)), "-0.5");
        assert_eq!(fixed_s.format_to_edit(&v(0xf8, 8)), "-0.5:4");
        assert_eq!(fixed.format_to_view(&Value::all_high_z(8)), "Z");
        assert_eq!(fixed.format_to_edit(&Value::all_high_z(8)), "Z");
        assert_eq!(fixed.str_len(8), 7);
        assert_eq!(fixed_s.str_len(8), 7);
        assert!(!fixed.is_suited_for_addresses());
        assert!(fixed.is_separator_in_front_of(8, 4));
        assert!(!fixed.is_separator_in_front_of(8, 3));
        let zero = IntFormat::Fixed.create_formatter(FormatOptions { fixed_point: 0 });
        assert_eq!(zero.format_to_view(&v(5, 8)), "5.0");
        assert_eq!(zero.format_to_edit(&v(5, 8)), "5.0:0");
    }

    #[test]
    fn floating_point_formatter() {
        let float = IntFormat::Floating.formatter();
        let f15 = v(0x3fc0_0000, 32);
        assert_eq!(float.format_to_view(&f15), "1.5");
        assert_eq!(float.format_to_edit(&f15), "1.5");
        let d15 = v(0x3ff8_0000_0000_0000, 64);
        assert_eq!(float.format_to_view(&d15), "1.5");
        assert_eq!(float.format_to_edit(&d15), "1.5d");
        let f_nan = v(0x7fc0_0000, 32);
        assert_eq!(float.format_to_view(&f_nan), "NaN");
        assert_eq!(float.format_to_edit(&f_nan), "0x7FC00000");
        let d_inf = v(0x7ff0_0000_0000_0000, 64);
        assert_eq!(float.format_to_view(&d_inf), "Infinity");
        assert_eq!(float.format_to_edit(&d_inf), "0x7FF0000000000000");
        let d_nan = v(0x7ff8_0000_0000_0000, 64);
        assert_eq!(float.format_to_view(&d_nan), "NaN");
        assert_eq!(float.format_to_edit(&d_nan), "0x7FF8000000000000");
        let other = v(0x1234, 16);
        assert_eq!(float.format_to_view(&other), "0x1234");
        assert_eq!(float.format_to_edit(&other), "0x1234");
        assert_eq!(float.format_to_view(&Value::all_high_z(32)), "Z");
        assert_eq!(float.format_to_edit(&Value::all_high_z(32)), "Z");
        assert_eq!(float.str_len(32), 10);
        assert_eq!(float.str_len(64), 18);
        assert_eq!(float.str_len(16), 6);
        assert!(!float.is_suited_for_addresses());
        assert!(float.is_separator_in_front_of(32, 31));
        assert!(float.is_separator_in_front_of(32, 23));
        assert!(float.is_separator_in_front_of(64, 63));
        assert!(float.is_separator_in_front_of(64, 52));
        assert!(float.is_separator_in_front_of(16, 4));
    }
    #[test]
    fn java_double_strings_match_oracle() {
        let doubles: &[(f64, &str)] = &[
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (1.5, "1.5"),
            (0.1, "0.1"),
            (0.001, "0.001"),
            (0.0001, "1.0E-4"),
            (1e-3, "0.001"),
            (1e-4, "1.0E-4"),
            (1e7, "1.0E7"),
            (9999999.0, "9999999.0"),
            (1e20, "1.0E20"),
            (1.2345678901234567, "1.2345678901234567"),
            (std::f64::consts::PI, "3.141592653589793"),
            (-std::f64::consts::PI, "-3.141592653589793"),
            (1.0 / 3.0, "0.3333333333333333"),
            (123456.789, "123456.789"),
            (0.000123456, "1.23456E-4"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
            (2.5e-5, "2.5E-5"),
            (1.7976931348623157e308, "1.7976931348623157E308"),
            (4.9e-324, "4.9E-324"),
            (f64::MIN_POSITIVE, "2.2250738585072014E-308"),
        ];
        for (value, expected) in doubles {
            assert_eq!(java_double_to_string(*value), *expected, "double {value:?}");
        }
    }

    #[test]
    fn java_float_strings_match_oracle() {
        let floats: &[(f32, &str)] = &[
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (1.5, "1.5"),
            (0.1, "0.1"),
            (0.001, "0.001"),
            (0.0001, "1.0E-4"),
            (1e7, "1.0E7"),
            (9999999.0, "9999999.0"),
            (1e20, "1.0E20"),
            (std::f32::consts::PI, "3.1415927"),
            (-std::f32::consts::PI, "-3.1415927"),
            (1.0 / 3.0, "0.33333334"),
            (123_456.79, "123456.79"),
            (0.000123456, "1.23456E-4"),
            (f32::NAN, "NaN"),
            (f32::INFINITY, "Infinity"),
            (f32::NEG_INFINITY, "-Infinity"),
            (f32::MAX, "3.4028235E38"),
            (f32::from_bits(1), "1.4E-45"),
            (f32::MIN_POSITIVE, "1.1754944E-38"),
        ];
        for (value, expected) in floats {
            assert_eq!(java_float_to_string(*value), *expected, "float {value:?}");
        }
        assert_eq!(java_float_to_int_bits(f32::NAN), 0x7fc0_0000);
        assert_eq!(java_double_to_long_bits(f64::NAN), 0x7ff8_0000_0000_0000);
        assert_eq!(java_float_to_int_bits(1.5), 1.5f32.to_bits());
        assert_eq!(java_double_to_long_bits(1.5), 1.5f64.to_bits());
    }
    #[test]
    fn drag_value_matches_java() {
        let def = IntFormat::Def.formatter();
        assert_eq!(def.drag_value(0, 8, 0.5), 128);
        assert_eq!(def.drag_value(250, 8, 0.5), 255);
        assert_eq!(def.drag_value(10, 8, -0.5), 0);
        assert_eq!(def.drag_value(0, 8, -0.5), 0);
        // Unsigned 64-bit quirk: max = mask(64) = -1 -> always 0.
        assert_eq!(def.drag_value(0, 64, 0.5), 0);
        assert_eq!(def.drag_value(123, 64, 0.5), 0);
        assert_eq!(def.drag_value(123, 64, -0.5), 0);

        let decs = IntFormat::DecSigned.formatter();
        assert_eq!(decs.drag_value(0, 8, 0.5), 64);
        assert_eq!(decs.drag_value(-128, 8, -0.5), -128);
        assert_eq!(decs.drag_value(127, 8, 0.5), 127);
        assert_eq!(decs.drag_value(0, 64, 0.5), 4611686018427387904);
        // Java's `initial + Math.round(max * inc)` overflows long here and
        // wraps to -4611686018427387905 before the min/max clamp.
        assert_eq!(decs.drag_value(i64::MAX, 64, 0.5), -4611686018427387905);

        let fixed = IntFormat::FixedSigned.create_formatter(FormatOptions { fixed_point: 4 });
        assert_eq!(fixed.drag_value(0, 8, 0.5), 64);

        let float = IntFormat::Floating.formatter();
        let one = 1.0f32.to_bits() as i64;
        let moved = float.drag_value(one, 32, 0.5);
        assert_eq!(f32::from_bits(moved as u32), 3.0);
        let zero = 0.0f32.to_bits() as i64;
        let moved = float.drag_value(zero, 32, 0.5);
        assert_eq!(f32::from_bits(moved as u32), 2.0);
        let nan = 0x7fc0_0000i64;
        let moved = float.drag_value(nan, 32, 0.5);
        assert_eq!(f32::from_bits(moved as u32), 2.0);
        assert_eq!(float.drag_value(0, 8, 0.5), 128);
    }
}
