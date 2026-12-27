//! Small, dependency-free text measurement helpers.
//!
//! The draw list stores text as strings plus a font size and lets the UI
//! layer rasterise it. For geometry (label bounds, right/centre alignment,
//! truncation) we only need a cheap width estimate, so this module uses
//! average glyph factors instead of real font metrics.

/// Estimated advance width of `text` in the same units as `size`.
pub(crate) fn estimate_width(text: &str, size: f32, mono: bool, bold: bool) -> f32 {
    let mut units = 0.0f32;
    for ch in text.chars() {
        units += char_factor(ch, mono);
    }
    units * size * if bold { 1.04 } else { 1.0 }
}

fn char_factor(ch: char, mono: bool) -> f32 {
    if ch == '\t' {
        return 4.0 * 0.6;
    }
    if ch == ' ' {
        return if mono { 0.65 } else { 0.32 };
    }
    if (ch as u32) >= 0x2E80 {
        // CJK and other full-width glyphs.
        return 1.0;
    }
    if mono {
        return 0.65;
    }
    match ch {
        'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '!' | '\'' | '|' => 0.3,
        'm' | 'w' | 'M' | 'W' => 0.84,
        'f' | 't' | 'r' => 0.36,
        'I' => 0.32,
        c if c.is_ascii_uppercase() => 0.64,
        c if c.is_ascii_digit() => 0.58,
        c if c.is_ascii_lowercase() => 0.52,
        _ => 0.56,
    }
}

/// Truncates `text` with a trailing ellipsis so that its estimated width
/// does not exceed `max_w`. Returns the original text when it already fits.
#[allow(dead_code)]
pub(crate) fn truncate_to_width(
    text: &str,
    max_w: f32,
    size: f32,
    mono: bool,
    bold: bool,
) -> String {
    if max_w <= 0.0 || estimate_width(text, size, mono, bold) <= max_w {
        return text.to_string();
    }
    let ellipsis_w = estimate_width("…", size, mono, bold);
    let mut out = String::new();
    let mut used = 0.0f32;
    for ch in text.chars() {
        let w = estimate_width(ch.encode_utf8(&mut [0u8; 4]), size, mono, bold);
        if used + w + ellipsis_w > max_w {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

/// Splits raw `Description`-style multilingual text into plain default text.
///
/// Digital stores translations inline as `default {{de deutsch}} {{fr ...}}`;
/// the default (English/neutral) text precedes the first `{{`.
pub(crate) fn eval_multilingual(text: &str) -> String {
    let mut out = String::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 1 < bytes.len()
            && bytes[i] == b'{'
            && bytes[i + 1] == b'{'
            && let Some(rel) = text[i + 2..].find("}}")
        {
            i += 2 + rel + 2;
            continue;
        }
        let ch = text[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_estimate_and_truncation() {
        assert!(estimate_width("Hello", 10.0, false, false) > 20.0);
        assert!(
            estimate_width("iiii", 10.0, false, false) < estimate_width("WWWW", 10.0, false, false)
        );
        assert!(estimate_width("AB", 10.0, true, false) > estimate_width("AB", 10.0, false, false));
        assert_eq!(
            truncate_to_width("short", 1000.0, 12.0, false, false),
            "short"
        );
        let t = truncate_to_width("A very long component name", 40.0, 12.0, false, false);
        assert!(t.ends_with('…'));
        assert!(t.chars().count() < "A very long component name".chars().count());
    }

    #[test]
    fn multilingual_default_text() {
        assert_eq!(
            eval_multilingual("16-Bit SRAM {{de 16-Bit SRAM}}"),
            "16-Bit SRAM"
        );
        assert_eq!(eval_multilingual("plain"), "plain");
        assert_eq!(eval_multilingual("{{de nur deutsch}}"), "");
    }
}
