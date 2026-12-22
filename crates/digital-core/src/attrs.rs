//! Element attributes as they appear in `.dig` files.
//!
//! The XML layer (crates/digital-formats) converts every `<entry>` of an
//! `<elementAttributes>` / circuit `<attributes>` block into an [`AttrValue`],
//! keyed by the entry's `<string>` name. Values keep their original XML tag
//! so unknown attributes survive round trips.

use std::collections::BTreeMap;

/// A raw attribute value preserving the XStream element tag.
#[derive(Clone, Debug, PartialEq)]
pub enum AttrValue {
    /// A scalar element whose text is the value (`<int>4</int>`, `<string>…</string>`).
    Text(String),
    /// An element with attributes and/or child elements (`<rotation rotation="3"/>`,
    /// `<inverterConfig><string>In_1</string></inverterConfig>`).
    Tagged {
        tag: String,
        attrs: Vec<(String, String)>,
        children: Vec<AttrValue>,
        text: String,
    },
}

impl AttrValue {
    pub fn text(value: impl Into<String>) -> Self {
        AttrValue::Text(value.into())
    }

    pub fn tagged(tag: impl Into<String>) -> Self {
        AttrValue::Tagged {
            tag: tag.into(),
            attrs: Vec::new(),
            children: Vec::new(),
            text: String::new(),
        }
    }

    /// The textual form of the value (for `Tagged`, its direct text).
    pub fn as_text(&self) -> &str {
        match self {
            AttrValue::Text(s) => s,
            AttrValue::Tagged { text, .. } => text,
        }
    }

    /// Text of the single child if this value is a wrapper around one child.
    pub fn child_text(&self) -> Option<&str> {
        match self {
            AttrValue::Text(s) => Some(s),
            AttrValue::Tagged { children, .. } => {
                if children.len() == 1 {
                    Some(children[0].as_text())
                } else {
                    None
                }
            }
        }
    }

    pub fn tag(&self) -> Option<&str> {
        match self {
            AttrValue::Text(_) => None,
            AttrValue::Tagged { tag, .. } => Some(tag),
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        match self {
            AttrValue::Text(_) => None,
            AttrValue::Tagged { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str()),
        }
    }

    pub fn children(&self) -> &[AttrValue] {
        match self {
            AttrValue::Text(_) => &[],
            AttrValue::Tagged { children, .. } => children,
        }
    }

    /// First non-empty text found anywhere below this value (depth first).
    pub fn deep_text(&self) -> String {
        let own = self.as_text();
        if !own.trim().is_empty() {
            return own.to_string();
        }
        for c in self.children() {
            let t = c.deep_text();
            if !t.is_empty() {
                return t;
            }
        }
        String::new()
    }
}

/// The attribute map of one visual element or one circuit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attrs {
    map: BTreeMap<String, AttrValue>,
}

impl Attrs {
    pub fn new() -> Self {
        Attrs::default()
    }

    pub fn insert(&mut self, key: impl Into<String>, value: AttrValue) -> Option<AttrValue> {
        self.map.insert(key.into(), value)
    }

    pub fn get(&self, key: &str) -> Option<&AttrValue> {
        self.map.get(key)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &AttrValue)> {
        self.map.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Textual value of a key, if present.
    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(|v| v.as_text())
    }

    pub fn string(&self, key: &str) -> String {
        self.get_str(key).unwrap_or("").to_string()
    }

    pub fn string_or(&self, key: &str, default: &str) -> String {
        match self.get_str(key) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => default.to_string(),
        }
    }

    /// Java `ElementAttributes.get` for int-like keys (defaults supplied by caller).
    pub fn int_or(&self, key: &str, default: i64) -> i64 {
        self.get_str(key)
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(default)
    }

    pub fn bool_or(&self, key: &str, default: bool) -> bool {
        match self.get_str(key).map(|s| s.trim().to_ascii_lowercase()) {
            Some(s) if s == "true" => true,
            Some(s) if s == "false" => false,
            _ => default,
        }
    }

    /// `Label` attribute (never null; empty when unset).
    pub fn label(&self) -> String {
        self.string("Label")
    }

    /// Children texts of a list-valued attribute (`<inverterConfig><string>..`).
    pub fn list(&self, key: &str) -> Vec<String> {
        match self.map.get(key) {
            Some(AttrValue::Tagged { children, .. }) => {
                children.iter().map(|c| c.as_text().to_string()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Rotation (0..3), default 0.
    pub fn rotation(&self) -> i64 {
        match self.map.get("rotation") {
            Some(AttrValue::Tagged { attrs, .. }) => attrs
                .iter()
                .find(|(k, _)| k == "rotation")
                .and_then(|(_, v)| v.trim().parse::<i64>().ok())
                .unwrap_or(0),
            Some(AttrValue::Text(s)) => s.trim().parse::<i64>().unwrap_or(0),
            None => 0,
        }
    }

    /// `mirror` flag, default false.
    pub fn mirror(&self) -> bool {
        self.bool_or("mirror", false)
    }

    /// `inverterConfig` input names.
    pub fn inverter_config(&self) -> Vec<String> {
        self.list("inverterConfig")
    }

    /// `Bits` default 1; some elements use other keys via `int_or`.
    pub fn bits(&self) -> u32 {
        let v = self.int_or("Bits", 1);
        let v = v.clamp(0, 64);
        v as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_getters() {
        let mut a = Attrs::new();
        a.insert("Bits", AttrValue::text("4"));
        a.insert("Inputs", AttrValue::text("3"));
        a.insert("isHighZ", AttrValue::text("true"));
        a.insert("Label", AttrValue::text("A_i"));
        assert_eq!(a.bits(), 4);
        assert_eq!(a.int_or("Inputs", 2), 3);
        assert_eq!(a.int_or("Missing", 2), 2);
        assert!(a.bool_or("isHighZ", false));
        assert_eq!(a.label(), "A_i");
    }

    #[test]
    fn rotation_and_lists() {
        let mut a = Attrs::new();
        a.insert(
            "rotation",
            AttrValue::Tagged {
                tag: "rotation".into(),
                attrs: vec![("rotation".into(), "3".into())],
                children: vec![],
                text: String::new(),
            },
        );
        a.insert(
            "inverterConfig",
            AttrValue::Tagged {
                tag: "inverterConfig".into(),
                attrs: vec![],
                children: vec![AttrValue::text("In_1"), AttrValue::text("In_3")],
                text: String::new(),
            },
        );
        assert_eq!(a.rotation(), 3);
        assert_eq!(
            a.inverter_config(),
            vec!["In_1".to_string(), "In_3".to_string()]
        );
    }
}
