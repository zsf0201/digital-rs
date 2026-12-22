//! Bit helpers, value model and number formatting.
//!
//! Mirrors the observable semantics of `de.neemann.digital.core.Bits`,
//! `Value`, `ObservableValue` and `IntFormat`. All arithmetic is 64-bit
//! two's complement with Java-compatible shift/mask rules (width is capped
//! at 64 bits, matching the original implementation).

pub const DIGITS: &[u8; 16] = b"0123456789ABCDEF";

/// Shifts a value up (Java `Bits.up`): shift counts >= 64 yield 0.
#[inline]
pub fn bits_up(val: u64, bits: u32) -> u64 {
    if bits < 64 { val << bits } else { 0 }
}

/// Shifts a value down logically (Java `Bits.down`): >= 64 yields 0.
#[inline]
pub fn bits_down(val: u64, bits: u32) -> u64 {
    if bits < 64 { val >> bits } else { 0 }
}

/// Mask with the lowest `bits` bits set; bits >= 64 yields all ones.
#[inline]
pub fn mask(bits: u32) -> u64 {
    if bits < 64 {
        (1u64 << bits) - 1
    } else {
        u64::MAX
    }
}

/// The signed flag bit (`1 << (bits - 1)`), Java `Bits.signedFlagMask`.
#[inline]
pub fn signed_flag_mask(bits: u32) -> u64 {
    bits_up(1, bits.wrapping_sub(1))
}

#[inline]
pub fn is_negative(value: u64, bits: u32) -> bool {
    (value & signed_flag_mask(bits)) != 0
}

/// Sign extension, Java `Bits.signExtend`: `bits >= 64` returns value as is.
#[inline]
pub fn sign_extend(value: u64, bits: u32) -> u64 {
    if bits >= 64 || (value & signed_flag_mask(bits)) == 0 {
        value
    } else {
        value | !mask(bits)
    }
}

/// Java `Bits.binLn2`: number of bits needed to store `b`.
pub fn bin_ln2(b: u64) -> u32 {
    let mut out_bits = 1u32;
    while (1u64 << out_bits) <= b && out_bits < 63 {
        out_bits += 1;
    }
    out_bits
}

/// Java `Bits.removeBitFromValue`.
pub fn remove_bit_from_value(value: i32, bit: u32) -> i32 {
    if bit > 0 && bit < 31 {
        let high = value & !((1i32 << (bit + 1)) - 1);
        (high >> 1) | (value & ((1i32 << bit) - 1))
    } else {
        value >> 1
    }
}

/// Decode error mirroring `Bits.NumberFormatException` (message carries
/// the offending string and the 1-based position).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    pub input: String,
    pub pos: usize,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "invalid number format: {} (at {})",
            self.input,
            self.pos + 1
        )
    }
}
impl std::error::Error for DecodeError {}

/// Java `Bits.decode(str)` (no floats).
pub fn decode(str_: &str) -> Result<u64, DecodeError> {
    decode_with(str_, false)
}

/// Java `Bits.decode(str, parseFloats)`.
pub fn decode_with(str_: &str, parse_floats: bool) -> Result<u64, DecodeError> {
    let trimmed = str_.trim();
    if trimmed.is_empty() {
        return Ok(0);
    }
    let s: Vec<char> = trimmed.chars().collect();
    let err = |p: usize| DecodeError {
        input: trimmed.to_string(),
        pos: p,
    };

    if let Some(colon) = trimmed.find(':') {
        // fixed point: "x:frac" => round(x * 2^frac)
        let frac = trimmed[colon + 1..].trim().parse::<i32>().map(|v| v.abs());
        let whole = trimmed[..colon].trim().parse::<f64>();
        return match (frac, whole) {
            (Ok(f), Ok(w)) if f < 64 => Ok((w * (1u64 << f) as f64).round() as i64 as u64),
            _ => Err(err(0)),
        };
    }
    if parse_floats && trimmed.contains('.') {
        if let Some(stripped) = trimmed
            .strip_suffix('d')
            .or_else(|| trimmed.strip_suffix('D'))
        {
            if let Ok(d) = stripped.parse::<f64>() {
                return Ok(d.to_bits());
            }
            return Err(err(0));
        }
        if let Ok(f) = trimmed.parse::<f32>() {
            // Java floatToIntBits widens the int to long with sign extension.
            return Ok((f.to_bits() as i32 as i64) as u64);
        }
        return Err(err(0));
    }

    let mut p = 0usize;
    let mut neg = false;
    if s[p] == '-' {
        neg = true;
        p += 1;
    }
    if p >= s.len() {
        return Err(err(p));
    }

    let mut was_zero = false;
    while p < s.len() && s[p] == '0' {
        was_zero = true;
        p += 1;
    }
    if p >= s.len() {
        return Ok(0);
    }

    let radix: u32;
    if was_zero {
        if neg {
            return Err(err(p));
        }
        match s[p] {
            'x' | 'X' => {
                radix = 16;
                p += 1;
                if p == s.len() {
                    return Err(err(p));
                }
            }
            'b' | 'B' => {
                radix = 2;
                p += 1;
                if p == s.len() {
                    return Err(err(p));
                }
            }
            _ => radix = 8,
        }
    } else if s[p] == '\'' {
        if neg {
            return Err(err(p));
        }
        p += 1;
        if p == s.len() {
            return Err(err(p));
        }
        return Ok(s[p] as u64);
    } else {
        radix = 10;
    }

    let mut val: u64 = 0;
    while p < s.len() {
        let d = s[p].to_digit(radix);
        match d {
            Some(d) => {
                val = val.wrapping_mul(radix as u64).wrapping_add(d as u64);
                p += 1;
            }
            None => return Err(err(p)),
        }
    }
    if neg {
        return Ok((val as i64).wrapping_neg() as u64);
    }
    Ok(val)
}

/// Java `IntFormat.toShortHex`: 0 -> "0"; values containing A-F or single
/// digit return without prefix; otherwise "0x…".
pub fn to_short_hex(value: u64) -> String {
    if value == 0 {
        return "0".to_string();
    }
    let mut v = value;
    let mut was_char = false;
    let mut buf = [0u8; 16];
    let mut p = 16usize;
    while v != 0 {
        let d = (v & 0xf) as usize;
        if d >= 10 {
            was_char = true;
        }
        p -= 1;
        buf[p] = DIGITS[d];
        v >>= 4;
    }
    let digits = std::str::from_utf8(&buf[p..]).unwrap();
    if was_char || p == 15 {
        digits.to_string()
    } else {
        format!("0x{digits}")
    }
}

/// `zMaskString` in `ObservableValue`: per-bit rendering with `z` for high-Z
/// bits (MSB first).
pub fn z_mask_string(value: u64, high_z: u64, bits: u32) -> String {
    let mut out = String::with_capacity(bits as usize);
    let mut m = bits_up(1, bits.wrapping_sub(1));
    for _ in 0..bits {
        if (high_z & m) != 0 {
            out.push('z');
        } else if (value & m) != 0 {
            out.push('1');
        } else {
            out.push('0');
        }
        m >>= 1;
    }
    out
}

/// Snapshot of a signal value: numeric value, per-bit high-Z mask and width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    value: u64,
    high_z: u64,
    bits: u32,
    mask: u64,
}

impl Value {
    /// All bits high-Z (the `Value(int bits)` constructor).
    pub fn all_high_z(bits: u32) -> Self {
        let m = mask(bits);
        Value {
            value: 0,
            high_z: m,
            bits,
            mask: m,
        }
    }

    pub fn new(value: u64, bits: u32) -> Self {
        let m = mask(bits);
        Value {
            value: value & m,
            high_z: 0,
            bits,
            mask: m,
        }
    }

    pub fn from_parts(value: u64, high_z: u64, bits: u32) -> Self {
        let m = mask(bits);
        let hz = high_z & m;
        Value {
            value: value & m & !hz,
            high_z: hz,
            bits,
            mask: m,
        }
    }

    pub fn bits(&self) -> u32 {
        self.bits
    }
    pub fn value(&self) -> u64 {
        self.value
    }
    pub fn high_z(&self) -> u64 {
        self.high_z
    }
    pub fn mask(&self) -> u64 {
        self.mask
    }
    pub fn is_high_z(&self) -> bool {
        self.high_z != 0
    }

    /// Signed interpretation (Java `Value.getValueSigned`).
    pub fn value_signed(&self) -> i64 {
        let v = self.value;
        if (v & signed_flag_mask(self.bits)) != 0 {
            (v | !self.mask) as i64
        } else {
            v as i64
        }
    }

    /// Java `Value.isEqual`.
    pub fn is_equal(&self, other: &Value) -> bool {
        if self.high_z != other.high_z {
            return false;
        }
        let m = !self.high_z;
        (self.value & m) == (other.value & m)
    }

    /// Java `Value.toString` (no DONTCARE/CLOCK here; see `VectorValue`).
    pub fn format(&self) -> String {
        if self.high_z != 0 {
            if self.high_z == self.mask {
                "Z".to_string()
            } else {
                z_mask_string(self.value, self.high_z, self.bits)
            }
        } else {
            to_short_hex(self.value)
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.format())
    }
}

/// The test-vector cell value (Java `testing.parser.TestRow` cells are
/// `de.neemann.digital.core.Value` extended with DONTCARE and CLOCK).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorValue {
    /// `X`: don't care
    DontCare,
    /// `C`: clock column
    Clock,
    /// ordinary or high-Z value
    Value(Value),
}

impl VectorValue {
    pub fn dont_care() -> Self {
        VectorValue::DontCare
    }
    pub fn clock() -> Self {
        VectorValue::Clock
    }
    pub fn z(bits: u32) -> Self {
        VectorValue::Value(Value::all_high_z(bits))
    }
    pub fn number(v: u64, bits: u32) -> Self {
        VectorValue::Value(Value::new(v, bits))
    }
    pub fn is_dont_care(&self) -> bool {
        matches!(self, VectorValue::DontCare)
    }
    pub fn is_clock(&self) -> bool {
        matches!(self, VectorValue::Clock)
    }

    /// Java `Value.toString()` including DONTCARE ("X") and CLOCK ("C").
    pub fn format(&self) -> String {
        match self {
            VectorValue::DontCare => "X".to_string(),
            VectorValue::Clock => "C".to_string(),
            VectorValue::Value(v) => v.format(),
        }
    }
}

impl std::fmt::Display for VectorValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.format())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_and_extends() {
        assert_eq!(mask(1), 1);
        assert_eq!(mask(64), u64::MAX);
        assert_eq!(mask(0), 0);
        assert_eq!(bits_up(1, 64), 0);
        assert_eq!((bits_up(1, 64).wrapping_sub(1)), u64::MAX);
        assert_eq!(sign_extend(0b111, 3), u64::MAX); // -1
        assert_eq!(sign_extend(0b011, 3), 0b011);
    }

    #[test]
    fn decode_radix_rules() {
        assert_eq!(decode("0x1F").unwrap(), 31);
        assert_eq!(decode("0b1010").unwrap(), 10);
        assert_eq!(decode("010").unwrap(), 8);
        assert_eq!(decode("08").unwrap_err().pos, 1);
        assert_eq!(decode("-5").unwrap(), (-5i64) as u64);
        assert_eq!(decode("-0").unwrap(), 0);
        assert_eq!(decode("'A").unwrap(), 65);
        assert_eq!(decode("0x").unwrap_err().pos, 2);
    }

    #[test]
    fn short_hex_mirrors_java() {
        assert_eq!(to_short_hex(0), "0");
        assert_eq!(to_short_hex(9), "9");
        assert_eq!(to_short_hex(10), "A");
        assert_eq!(to_short_hex(0x10), "0x10");
        assert_eq!(to_short_hex(0x100), "0x100");
        assert_eq!(to_short_hex(0xab), "AB");
    }

    #[test]
    fn value_display() {
        assert_eq!(Value::new(10, 4).format(), "A");
        assert_eq!(Value::all_high_z(4).format(), "Z");
        assert_eq!(Value::from_parts(0b1010, 0b0100, 4).format(), "1z10");
    }
}
