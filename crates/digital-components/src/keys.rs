//! Key metadata for `AllowSetAttributes` (`Keys.java` / `AllowSetAttributes`).
//!
//! HGS `generic` code accesses element attributes through `this` /
//! `addComponent` handles: `allow_set` (`HGSMap`) fields. Java derives the
//! expected value type from the `Key`'s default value and converts integer
//! values before assigning (`SubstituteLibrary.AllowSetAttributes`). This
//! module reproduces the subset of `Keys` used by `.dig` generic code,
//! together with reading/writing [`AttrValue`]s.

use digital_core::attrs::{AttrValue, Attrs};
use digital_hgs::{EvalError, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Int,
    Long,
    Str,
    Bool,
    Color,
    Rotation,
    InverterConfig,
    DataField,
}

pub struct KeyInfo {
    pub name: &'static str,
    pub kind: KeyKind,
    /// Default for numeric / bool keys (`0` = false, `1` = true).
    pub int_default: i64,
    /// Default for string keys.
    pub str_default: &'static str,
}

/// Known attribute keys (subset of `Keys.java` used by generic examples and
/// the elements reachable through `addComponent`).
const KEYS: &[KeyInfo] = &[
    KeyInfo {
        name: "Bits",
        kind: KeyKind::Int,
        int_default: 1,
        str_default: "",
    },
    KeyInfo {
        name: "inputBits",
        kind: KeyKind::Int,
        int_default: 8,
        str_default: "",
    },
    KeyInfo {
        name: "outputBits",
        kind: KeyKind::Int,
        int_default: 16,
        str_default: "",
    },
    KeyInfo {
        name: "Inputs",
        kind: KeyKind::Int,
        int_default: 2,
        str_default: "",
    },
    KeyInfo {
        name: "Label",
        kind: KeyKind::Str,
        int_default: 0,
        str_default: "",
    },
    KeyInfo {
        name: "Size",
        kind: KeyKind::Int,
        int_default: 1,
        str_default: "",
    },
    KeyInfo {
        name: "Value",
        kind: KeyKind::Long,
        int_default: 1,
        str_default: "",
    },
    KeyInfo {
        name: "Default",
        kind: KeyKind::Long,
        int_default: 0,
        str_default: "",
    },
    KeyInfo {
        name: "Color",
        kind: KeyKind::Color,
        int_default: 0xff0000,
        str_default: "",
    },
    KeyInfo {
        name: "Input Splitting",
        kind: KeyKind::Str,
        int_default: 0,
        str_default: "4,4",
    },
    KeyInfo {
        name: "Output Splitting",
        kind: KeyKind::Str,
        int_default: 0,
        str_default: "8",
    },
    KeyInfo {
        name: "rotation",
        kind: KeyKind::Rotation,
        int_default: 0,
        str_default: "",
    },
    KeyInfo {
        name: "NetName",
        kind: KeyKind::Str,
        int_default: 0,
        str_default: "",
    },
    KeyInfo {
        name: "Width",
        kind: KeyKind::Int,
        int_default: 3,
        str_default: "",
    },
    KeyInfo {
        name: "AddrBits",
        kind: KeyKind::Int,
        int_default: 2,
        str_default: "",
    },
    KeyInfo {
        name: "isHighZ",
        kind: KeyKind::Bool,
        int_default: 0,
        str_default: "",
    },
    KeyInfo {
        name: "isProgramMemory",
        kind: KeyKind::Bool,
        int_default: 0,
        str_default: "",
    },
    KeyInfo {
        name: "invertOutput",
        kind: KeyKind::Bool,
        int_default: 1,
        str_default: "",
    },
    KeyInfo {
        name: "inverterConfig",
        kind: KeyKind::InverterConfig,
        int_default: 0,
        str_default: "",
    },
    KeyInfo {
        name: "Data",
        kind: KeyKind::DataField,
        int_default: 0,
        str_default: "",
    },
];

pub fn key_info(name: &str) -> Option<&'static KeyInfo> {
    KEYS.iter().find(|k| k.name == name)
}

fn parse_int_text(s: &str) -> Option<i64> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()
    } else {
        t.parse::<i64>().ok()
    }
}

/// Java `AllowSetAttributes.hgsMapGet`: known keys never return null (default
/// applies when unset); unknown keys fall back to the raw attribute value.
pub fn attr_get(attrs: &Attrs, name: &str) -> Value {
    if let Some(info) = key_info(name) {
        return match info.kind {
            KeyKind::Str => Value::Str(
                attrs
                    .get_str(name)
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| info.str_default.to_string()),
            ),
            KeyKind::Bool => Value::Bool(attrs.bool_or(name, info.int_default != 0)),
            KeyKind::Int | KeyKind::Long => Value::Int(
                attrs
                    .get_str(name)
                    .and_then(parse_int_text)
                    .unwrap_or(info.int_default),
            ),
            KeyKind::Color => Value::Int(
                attrs
                    .get_str(name)
                    .and_then(parse_int_text)
                    .unwrap_or(info.int_default),
            ),
            KeyKind::Rotation => Value::Int(attrs.rotation()),
            KeyKind::InverterConfig => {
                Value::List(attrs.list(name).into_iter().map(Value::Str).collect())
            }
            KeyKind::DataField => Value::Str(attrs.string(name)),
        };
    }
    match attrs.get(name) {
        Some(v) => match v.as_text().trim() {
            s if s.eq_ignore_ascii_case("true") => Value::Bool(true),
            s if s.eq_ignore_ascii_case("false") => Value::Bool(false),
            s => match parse_int_text(s) {
                Some(n) => Value::Int(n),
                None => Value::Str(v.as_text().to_string()),
            },
        },
        None => Value::Null,
    }
}

/// Java `AllowSetAttributes` implicit type cast + `ElementAttributes.set`.
pub fn attr_set(attrs: &mut Attrs, name: &str, value: &Value) -> Result<(), EvalError> {
    let Some(info) = key_info(name) else {
        return Err(EvalError(format!("key {name} is invalid")));
    };
    match info.kind {
        KeyKind::Str => match value {
            Value::Str(s) => {
                attrs.insert(info.name, AttrValue::text(s.clone()));
                Ok(())
            }
            _ => Err(EvalError(format!("key {name} needs a String value"))),
        },
        KeyKind::Bool => match value {
            Value::Bool(b) => {
                attrs.insert(info.name, AttrValue::text(b.to_string()));
                Ok(())
            }
            _ => Err(EvalError(format!("key {name} needs a boolean value"))),
        },
        KeyKind::Int | KeyKind::Long | KeyKind::Color => {
            let n = value
                .as_int()
                .ok_or_else(|| EvalError(format!("key {name} needs an integer value")))?;
            attrs.insert(info.name, AttrValue::text(n.to_string()));
            Ok(())
        }
        KeyKind::Rotation => {
            let n = value
                .as_int()
                .ok_or_else(|| EvalError("key rotation needs an integer value".to_string()))?;
            let r = n.rem_euclid(4);
            attrs.insert(
                info.name,
                AttrValue::Tagged {
                    tag: "rotation".to_string(),
                    attrs: vec![("rotation".to_string(), r.to_string())],
                    children: Vec::new(),
                    text: String::new(),
                },
            );
            Ok(())
        }
        KeyKind::InverterConfig => match value {
            Value::List(items) => {
                // Java `InverterConfig.Builder`: every element uses toString().
                let children: Vec<AttrValue> = items
                    .iter()
                    .map(|v| AttrValue::text(v.display_string()))
                    .collect();
                attrs.insert(
                    info.name,
                    AttrValue::Tagged {
                        tag: "inverterConfig".to_string(),
                        attrs: Vec::new(),
                        children,
                        text: String::new(),
                    },
                );
                Ok(())
            }
            Value::Str(name) => {
                attrs.insert(
                    info.name,
                    AttrValue::Tagged {
                        tag: "inverterConfig".to_string(),
                        attrs: Vec::new(),
                        children: vec![AttrValue::text(name.clone())],
                        text: String::new(),
                    },
                );
                Ok(())
            }
            _ => Err(EvalError(format!("key {name} needs a list of pin names"))),
        },
        KeyKind::DataField => match value {
            Value::Str(s) => {
                attrs.insert(info.name, AttrValue::text(s.clone()));
                Ok(())
            }
            Value::List(items) => {
                // Java `DataField(long[])` from a list of numbers.
                let mut parts = Vec::with_capacity(items.len());
                for item in items {
                    let Some(n) = item.as_int() else {
                        return Err(EvalError(format!("key {name} needs numeric values")));
                    };
                    parts.push(format!("{:x}", n as u64));
                }
                attrs.insert(info.name, AttrValue::text(parts.join(",")));
                Ok(())
            }
            _ => Err(EvalError(format!("key {name} needs a DataField or string"))),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_roundtrip_and_defaults() {
        let mut a = Attrs::new();
        assert_eq!(attr_get(&a, "Bits"), Value::Int(1));
        attr_set(&mut a, "Bits", &Value::Int(16)).unwrap();
        assert_eq!(attr_get(&a, "Bits"), Value::Int(16));
        assert_eq!(a.int_or("Bits", 0), 16);
        assert_eq!(attr_get(&a, "Input Splitting"), Value::Str("4,4".into()));
        attr_set(&mut a, "Input Splitting", &Value::Str("4,1".into())).unwrap();
        assert_eq!(a.string("Input Splitting"), "4,1");
    }

    #[test]
    fn rotation_is_written_as_tagged_and_read_back() {
        let mut a = Attrs::new();
        attr_set(&mut a, "rotation", &Value::Int(6)).unwrap();
        assert_eq!(a.rotation(), 2);
        assert!(
            matches!(a.get("rotation"), Some(AttrValue::Tagged { tag, .. }) if tag == "rotation")
        );
    }

    #[test]
    fn unknown_key_is_rejected() {
        let mut a = Attrs::new();
        assert!(attr_set(&mut a, "NoSuchKey", &Value::Int(1)).is_err());
    }
}
