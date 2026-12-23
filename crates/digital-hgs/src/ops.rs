//! Value semantics, ported from `de.neemann.digital.hdl.hgs.Value` and the
//! binary operators in `Tokenizer.Token`.

use crate::ast::{BinOp, UnOp};
use crate::{EvalError, Value};

/// Java-ish class name used in error messages (`getClass().getSimpleName()`).
pub(crate) fn class_name(v: &Value) -> &'static str {
    match v {
        Value::Int(_) => "Long",
        Value::Double(_) => "Double",
        Value::Bool(_) => "Boolean",
        Value::Str(_) => "String",
        Value::List(_) => "ArrayList",
        Value::Map(_) => "HashMap",
        Value::Obj(_) => "HGSMap",
        Value::HostFn(_) => "InnerFunction",
        Value::Null => "null",
    }
}

/// `Value.toLong`: numbers (Long/Double) only.
pub(crate) fn to_long(v: &Value) -> Result<i64, EvalError> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Double(d) => Ok(*d as i64),
        other => Err(EvalError(format!(
            "not a number: {}",
            other.display_string()
        ))),
    }
}

/// `Value.toDouble`.
pub(crate) fn to_double(v: &Value) -> Result<f64, EvalError> {
    match v {
        Value::Int(i) => Ok(*i as f64),
        Value::Double(d) => Ok(*d),
        other => Err(EvalError(format!(
            "not a number: {}",
            other.display_string()
        ))),
    }
}

/// `Value.toInt` (Java `int`, i.e. 32 bit).
pub(crate) fn to_int(v: &Value) -> Result<i32, EvalError> {
    match v {
        Value::Int(i) => Ok(*i as i32),
        Value::Double(d) => {
            if d.is_nan() {
                Ok(0)
            } else if *d >= f64::from(i32::MAX) {
                Ok(i32::MAX)
            } else if *d <= f64::from(i32::MIN) {
                Ok(i32::MIN)
            } else {
                Ok(*d as i32)
            }
        }
        other => Err(EvalError(format!(
            "not a number: {}",
            other.display_string()
        ))),
    }
}

/// `Value.toBool`: Number (longValue != 0) or Boolean.
pub(crate) fn to_bool(v: &Value) -> Result<bool, EvalError> {
    match v {
        Value::Int(i) => Ok(*i != 0),
        Value::Double(d) => Ok((*d as i64) != 0),
        Value::Bool(b) => Ok(*b),
        other => Err(EvalError(format!(
            "Must be an integer or a bool, is: {}={}",
            class_name(other),
            other.display_string()
        ))),
    }
}

/// `Object.toString()` for a value; `None` for `Null` (Java would throw a
/// NullPointerException, we turn that into an evaluation error).
pub(crate) fn text_of(v: &Value) -> Result<String, EvalError> {
    if matches!(v, Value::Null) {
        Err(EvalError("null value used as a string".to_string()))
    } else {
        Ok(v.display_string())
    }
}

fn is_number(v: &Value) -> bool {
    matches!(v, Value::Int(_) | Value::Double(_))
}

fn is_double(v: &Value) -> bool {
    matches!(v, Value::Double(_))
}

/// Java `a.equals(b)` for two boxed values (only meaningful when at least
/// one of them is a `Double`, or for containers).
fn java_equals(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Double(x), Value::Double(y)) => {
            x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan())
        }
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::List(x), Value::List(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(a, b)| java_equals(a, b))
        }
        (Value::Map(x), Value::Map(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| {
                    y.iter()
                        .find(|(k2, _)| k2 == k)
                        .is_some_and(|(_, v2)| java_equals(v, v2))
                })
        }
        (Value::Obj(x), Value::Obj(y)) => x == y,
        (Value::HostFn(x), Value::HostFn(y)) => x == y,
        (Value::Null, Value::Null) => true,
        _ => false,
    }
}

/// `Value.equals`: `=` / `!=` in HGS.
pub(crate) fn equals(a: &Value, b: &Value) -> Result<bool, EvalError> {
    if matches!(a, Value::Null) || matches!(b, Value::Null) {
        return Err(EvalError("null value used in comparison".to_string()));
    }
    if is_double(a) || is_double(b) {
        return Ok(java_equals(a, b));
    }
    if is_number(a) && is_number(b) {
        return Ok(to_long(a)? == to_long(b)?);
    }
    if matches!(a, Value::Str(_)) || matches!(b, Value::Str(_)) {
        return Ok(text_of(a)? == text_of(b)?);
    }
    Ok(java_equals(a, b))
}

fn add(a: &Value, b: &Value) -> Result<Value, EvalError> {
    if is_double(a) || is_double(b) {
        return Ok(Value::Double(to_double(a)? + to_double(b)?));
    }
    if is_number(a) && is_number(b) {
        return Ok(Value::Int(to_long(a)?.wrapping_add(to_long(b)?)));
    }
    if matches!(a, Value::Str(_)) || matches!(b, Value::Str(_)) {
        let mut s = text_of(a)?;
        s.push_str(&text_of(b)?);
        return Ok(Value::Str(s));
    }
    Err(EvalError(format!(
        "arguments must be int or string, not {}+{}",
        class_name(a),
        class_name(b)
    )))
}

fn sub(a: &Value, b: &Value) -> Result<Value, EvalError> {
    if is_double(a) || is_double(b) {
        return Ok(Value::Double(to_double(a)? - to_double(b)?));
    }
    if is_number(a) && is_number(b) {
        return Ok(Value::Int(to_long(a)?.wrapping_sub(to_long(b)?)));
    }
    Err(EvalError(format!(
        "arguments must be int or double, not {}+{}",
        class_name(a),
        class_name(b)
    )))
}

fn mul(a: &Value, b: &Value) -> Result<Value, EvalError> {
    if is_double(a) || is_double(b) {
        return Ok(Value::Double(to_double(a)? * to_double(b)?));
    }
    if is_number(a) && is_number(b) {
        return Ok(Value::Int(to_long(a)?.wrapping_mul(to_long(b)?)));
    }
    Err(EvalError(format!(
        "arguments must be int or double, not {}+{}",
        class_name(a),
        class_name(b)
    )))
}

fn div(a: &Value, b: &Value) -> Result<Value, EvalError> {
    if is_double(a) || is_double(b) {
        return Ok(Value::Double(to_double(a)? / to_double(b)?));
    }
    if is_number(a) && is_number(b) {
        let x = to_long(a)?;
        let y = to_long(b)?;
        if y == 0 {
            return Err(EvalError("division by zero".to_string()));
        }
        return Ok(Value::Int(x.wrapping_div(y)));
    }
    Err(EvalError(format!(
        "arguments must be int or double, not {}+{}",
        class_name(a),
        class_name(b)
    )))
}

/// `%`: Java's `Tokenizer.Token.MOD` converts *both* operands with
/// `Value.toLong` (so even doubles are truncated) and uses Java's remainder
/// semantics (sign follows the dividend).
fn modulo(a: &Value, b: &Value) -> Result<Value, EvalError> {
    let x = to_long(a)?;
    let y = to_long(b)?;
    if y == 0 {
        return Err(EvalError("division by zero".to_string()));
    }
    Ok(Value::Int(x.wrapping_rem(y)))
}

fn bit_or(a: &Value, b: &Value) -> Result<Value, EvalError> {
    if is_number(a) && is_number(b) {
        return Ok(Value::Int(to_long(a)? | to_long(b)?));
    }
    Ok(Value::Bool(to_bool(a)? || to_bool(b)?))
}

fn bit_xor(a: &Value, b: &Value) -> Result<Value, EvalError> {
    if is_number(a) && is_number(b) {
        return Ok(Value::Int(to_long(a)? ^ to_long(b)?));
    }
    Ok(Value::Bool(to_bool(a)? ^ to_bool(b)?))
}

fn bit_and(a: &Value, b: &Value) -> Result<Value, EvalError> {
    if is_number(a) && is_number(b) {
        return Ok(Value::Int(to_long(a)? & to_long(b)?));
    }
    Ok(Value::Bool(to_bool(a)? && to_bool(b)?))
}

fn not(a: &Value) -> Result<Value, EvalError> {
    if is_number(a) {
        return Ok(Value::Int(!to_long(a)?));
    }
    Ok(Value::Bool(!to_bool(a)?))
}

fn neg(a: &Value) -> Result<Value, EvalError> {
    if let Value::Double(d) = a {
        return Ok(Value::Double(-*d));
    }
    Ok(Value::Int(to_long(a)?.wrapping_neg()))
}

fn less(a: &Value, b: &Value) -> Result<bool, EvalError> {
    if is_double(a) || is_double(b) {
        return Ok(to_double(a)? < to_double(b)?);
    }
    if is_number(a) && is_number(b) {
        return Ok(to_long(a)? < to_long(b)?);
    }
    if let (Value::Str(x), Value::Str(y)) = (a, b) {
        return Ok(x < y);
    }
    Err(EvalError(format!(
        "arguments must be int, double or string, not {}+{}",
        class_name(a),
        class_name(b)
    )))
}

fn less_equal(a: &Value, b: &Value) -> Result<bool, EvalError> {
    if is_double(a) || is_double(b) {
        return Ok(to_double(a)? <= to_double(b)?);
    }
    if is_number(a) && is_number(b) {
        return Ok(to_long(a)? <= to_long(b)?);
    }
    if let (Value::Str(x), Value::Str(y)) = (a, b) {
        return Ok(x <= y);
    }
    Err(EvalError(format!(
        "arguments must be int, double or string, not {}+{}",
        class_name(a),
        class_name(b)
    )))
}

/// Applies a binary operator (both operands already evaluated).
pub(crate) fn apply_binop(op: BinOp, a: &Value, b: &Value) -> Result<Value, EvalError> {
    match op {
        BinOp::Or => bit_or(a, b),
        BinOp::Xor => bit_xor(a, b),
        BinOp::And => bit_and(a, b),
        BinOp::Equal => Ok(Value::Bool(equals(a, b)?)),
        BinOp::NotEqual => Ok(Value::Bool(!equals(a, b)?)),
        BinOp::Less => Ok(Value::Bool(less(a, b)?)),
        BinOp::LessEqual => Ok(Value::Bool(less_equal(a, b)?)),
        BinOp::Greater => Ok(Value::Bool(less(b, a)?)),
        BinOp::GreaterEqual => Ok(Value::Bool(less_equal(b, a)?)),
        BinOp::ShiftLeft => {
            let x = to_long(a)?;
            let y = to_long(b)?;
            Ok(Value::Int(x.wrapping_shl(y as u32)))
        }
        BinOp::ShiftRight => {
            // Java `>>>`: unsigned right shift.
            let x = to_long(a)? as u64;
            let y = to_long(b)?;
            Ok(Value::Int(x.wrapping_shr(y as u32) as i64))
        }
        BinOp::Add => add(a, b),
        BinOp::Sub => sub(a, b),
        BinOp::Mul => mul(a, b),
        BinOp::Div => div(a, b),
        BinOp::Mod => modulo(a, b),
    }
}

/// Applies a unary operator.
pub(crate) fn apply_unop(op: UnOp, a: &Value) -> Result<Value, EvalError> {
    match op {
        UnOp::Neg => neg(a),
        UnOp::Not => not(a),
    }
}

/// Java-like formatting for doubles (keeps a trailing `.0` for integral values).
pub(crate) fn format_double(d: f64) -> String {
    if d.is_nan() {
        return "NaN".to_string();
    }
    if d.is_infinite() {
        return if d > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    let s = format!("{d}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_formatting() {
        assert_eq!(format_double(2.0), "2.0");
        assert_eq!(format_double(1.5), "1.5");
        assert_eq!(format_double(-0.25), "-0.25");
    }

    #[test]
    fn shift_semantics() {
        let neg_one = Value::Int(-1);
        let one = Value::Int(1);
        assert_eq!(
            apply_binop(BinOp::ShiftRight, &neg_one, &one).unwrap(),
            Value::Int(i64::MAX)
        );
        assert_eq!(
            apply_binop(BinOp::ShiftLeft, &one, &Value::Int(4)).unwrap(),
            Value::Int(16)
        );
        // shift count uses the low 6 bits
        assert_eq!(
            apply_binop(BinOp::ShiftLeft, &one, &Value::Int(65)).unwrap(),
            Value::Int(2)
        );
    }

    #[test]
    fn equals_semantics() {
        assert!(equals(&Value::Int(1), &Value::Str("1".into())).unwrap());
        assert!(!equals(&Value::Int(1), &Value::Bool(true)).unwrap());
        assert!(!equals(&Value::Double(1.0), &Value::Int(1)).unwrap());
        assert!(equals(&Value::Double(1.0), &Value::Double(1.0)).unwrap());
    }
}
