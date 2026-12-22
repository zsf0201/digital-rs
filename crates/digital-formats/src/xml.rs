//! Minimal XML DOM used for XStream `.dig`/`.fsm`/`.tru` files.
//!
//! The tree keeps element order, attributes and raw text so unknown XStream
//! types and attributes survive a read/write round trip untouched.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlElement {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XmlNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XmlNode {
    Element(XmlElement),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlError {
    pub message: String,
    pub offset: usize,
}

impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "XML error at byte {}: {}", self.offset, self.message)
    }
}
impl std::error::Error for XmlError {}

impl XmlElement {
    pub fn new(name: impl Into<String>) -> Self {
        XmlElement {
            name: name.into(),
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn element_children(&self) -> impl Iterator<Item = &XmlElement> {
        self.children.iter().filter_map(|n| match n {
            XmlNode::Element(e) => Some(e),
            XmlNode::Text(_) => None,
        })
    }

    pub fn elements(&self) -> Vec<&XmlElement> {
        self.element_children().collect()
    }

    pub fn child(&self, name: &str) -> Option<&XmlElement> {
        self.element_children().find(|e| e.name == name)
    }

    /// Concatenated text of direct text children.
    pub fn direct_text(&self) -> String {
        let mut out = String::new();
        for n in &self.children {
            if let XmlNode::Text(t) = n {
                out.push_str(t);
            }
        }
        out
    }

    /// Text of an element that only contains text (CDATA included).
    pub fn text(&self) -> String {
        self.direct_text()
    }

    /// Trimmed text of the first child element with the given name.
    pub fn child_text(&self, name: &str) -> Option<String> {
        self.child(name).map(|c| c.text())
    }

    /// Full text of the element tree (depth first), used for leaf wrapper lookups.
    pub fn deep_text(&self) -> String {
        if let Some(t) = self.children.iter().find_map(|n| match n {
            XmlNode::Text(t) => Some(t),
            _ => None,
        }) {
            return t.clone();
        }
        for c in self.element_children() {
            let t = c.deep_text();
            if !t.is_empty() {
                return t;
            }
        }
        String::new()
    }

    pub fn attr_i64(&self, name: &str) -> Option<i64> {
        self.attr(name).and_then(|v| v.trim().parse::<i64>().ok())
    }
}

struct Parser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Parser {
            src,
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn err<T>(&self, msg: impl Into<String>) -> Result<T, XmlError> {
        Err(XmlError {
            message: msg.into(),
            offset: self.pos,
        })
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn starts_with(&self, s: &str) -> bool {
        self.src[self.pos..].starts_with(s)
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn skip_misc(&mut self) -> Result<(), XmlError> {
        loop {
            self.skip_ws();
            if self.starts_with("<?") {
                match self.src[self.pos..].find("?>") {
                    Some(i) => self.pos += i + 2,
                    None => return self.err("unterminated processing instruction"),
                }
            } else if self.starts_with("<!--") {
                match self.src[self.pos..].find("-->") {
                    Some(i) => self.pos += i + 3,
                    None => return self.err("unterminated comment"),
                }
            } else if self.starts_with("<!DOCTYPE") {
                // Skip to matching '>' (no internal subset expected in .dig files).
                match self.src[self.pos..].find('>') {
                    Some(i) => self.pos += i + 1,
                    None => return self.err("unterminated doctype"),
                }
            } else {
                break;
            }
        }
        Ok(())
    }

    fn parse_name(&mut self) -> Result<String, XmlError> {
        let start = self.pos;
        while let Some(b) = self.peek() {
            let ok = b.is_ascii_alphanumeric()
                || b == b'_'
                || b == b'-'
                || b == b'.'
                || b == b':'
                || b >= 0x80;
            if ok {
                self.pos += 1;
            } else {
                break;
            }
        }
        if start == self.pos {
            return self.err("expected a name");
        }
        Ok(self.src[start..self.pos].to_string())
    }

    fn parse_attr_value(&mut self) -> Result<String, XmlError> {
        let quote = match self.peek() {
            Some(q @ (b'"' | b'\'')) => q,
            _ => return self.err("expected quoted attribute value"),
        };
        self.pos += 1;
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b == quote {
                let raw = &self.src[start..self.pos];
                self.pos += 1;
                return Ok(unescape(raw));
            }
            self.pos += 1;
        }
        self.err("unterminated attribute value")
    }

    fn parse_element(&mut self, depth: usize) -> Result<XmlElement, XmlError> {
        if depth > 400 {
            return self.err("XML nesting too deep");
        }
        if self.peek() != Some(b'<') {
            return self.err("expected '<'");
        }
        self.pos += 1;
        let name = self.parse_name()?;
        let mut el = XmlElement::new(name);
        // attributes
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'/') => {
                    self.pos += 1;
                    if self.peek() != Some(b'>') {
                        return self.err("expected '>' after '/'");
                    }
                    self.pos += 1;
                    return Ok(el);
                }
                Some(b'>') => {
                    self.pos += 1;
                    break;
                }
                Some(_) => {
                    let an = self.parse_name()?;
                    self.skip_ws();
                    if self.peek() != Some(b'=') {
                        return self.err("expected '=' after attribute name");
                    }
                    self.pos += 1;
                    self.skip_ws();
                    let av = self.parse_attr_value()?;
                    el.attrs.push((an, av));
                }
                None => return self.err("unexpected end of input in tag"),
            }
        }
        // content
        let mut text = String::new();
        loop {
            if self.pos >= self.bytes.len() {
                return self.err(format!("unclosed element <{}>", el.name));
            }
            if self.starts_with("</") {
                self.pos += 2;
                let end_name = self.parse_name()?;
                self.skip_ws();
                if self.peek() != Some(b'>') {
                    return self.err("expected '>' in closing tag");
                }
                self.pos += 1;
                if end_name != el.name {
                    return self.err(format!(
                        "mismatched closing tag </{end_name}> for <{}>",
                        el.name
                    ));
                }
                if !text.trim().is_empty() {
                    el.children.push(XmlNode::Text(text));
                }
                return Ok(el);
            } else if self.starts_with("<!--") {
                match self.src[self.pos..].find("-->") {
                    Some(i) => self.pos += i + 3,
                    None => return self.err("unterminated comment"),
                }
            } else if self.starts_with("<![CDATA[") {
                let start = self.pos + 9;
                match self.src[start..].find("]]>") {
                    Some(i) => {
                        text.push_str(&self.src[start..start + i]);
                        self.pos = start + i + 3;
                    }
                    None => return self.err("unterminated CDATA"),
                }
            } else if self.peek() == Some(b'<') {
                // flush pending text before child element to preserve order
                if !text.trim().is_empty() {
                    el.children.push(XmlNode::Text(std::mem::take(&mut text)));
                }
                text.clear();
                let child = self.parse_element(depth + 1)?;
                el.children.push(XmlNode::Element(child));
            } else {
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b == b'<' {
                        break;
                    }
                    self.pos += 1;
                }
                text.push_str(&unescape(&self.src[start..self.pos]));
            }
        }
    }
}

pub fn escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xd;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#xa;"),
            '\r' => out.push_str("&#xd;"),
            '\t' => out.push_str("&#x9;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(semi) = after.find(';').filter(|&e| e <= 12) {
            let ent = &after[..semi];
            let decoded: Option<char> = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(c) = decoded {
                out.push(c);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Parses a complete XML document and returns its root element.
pub fn parse_xml(src: &str) -> Result<XmlElement, XmlError> {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut p = Parser::new(src);
    p.skip_misc()?;
    if p.peek() != Some(b'<') {
        return p.err("expected root element");
    }
    let root = p.parse_element(0)?;
    p.skip_misc()?;
    if p.pos < p.bytes.len() {
        return p.err("trailing content after root element");
    }
    Ok(root)
}

fn write_element(el: &XmlElement, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    out.push_str(&pad);
    out.push('<');
    out.push_str(&el.name);
    for (k, v) in &el.attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(&escape_attr(v));
        out.push('"');
    }
    let has_children = !el.children.is_empty();
    if !has_children {
        out.push_str("/>");
        return;
    }
    out.push('>');
    let all_text = el.children.iter().all(|n| matches!(n, XmlNode::Text(_)));
    if all_text {
        for n in &el.children {
            if let XmlNode::Text(t) = n {
                out.push_str(&escape_text(t));
            }
        }
        out.push_str(&format!("</{}>", el.name));
        return;
    }
    out.push('\n');
    for n in &el.children {
        match n {
            XmlNode::Element(c) => {
                write_element(c, indent + 1, out);
                out.push('\n');
            }
            XmlNode::Text(t) => {
                if !t.trim().is_empty() {
                    out.push_str(&pad);
                    out.push_str("  ");
                    out.push_str(&escape_text(t));
                    out.push('\n');
                }
            }
        }
    }
    out.push_str(&pad);
    out.push_str(&format!("</{}>", el.name));
}

/// Serialises a document in the indented style used by XStream/Digital.
pub fn write_xml(root: &XmlElement) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    write_element(root, 0, &mut out);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_attrs_entities_cdata() {
        let x = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- comment -->
<circuit>
  <version>1</version>
  <a b="x&amp;y">t &lt; 1</a>
  <c><![CDATA[<raw> & stuff]]></c>
</circuit>"#;
        let root = parse_xml(x).unwrap();
        assert_eq!(root.name, "circuit");
        assert_eq!(root.child_text("version").unwrap(), "1");
        assert_eq!(root.child("a").unwrap().attr("b"), Some("x&y"));
        assert_eq!(root.child("a").unwrap().text(), "t < 1");
        assert_eq!(root.child("c").unwrap().text(), "<raw> & stuff");
    }

    #[test]
    fn roundtrip_preserves_tree() {
        let x = r#"<circuit><version>1</version><e a="1">
  <s>a &amp; b
line2</s>
  <empty/>
</e></circuit>"#;
        let root = parse_xml(x).unwrap();
        let text = write_xml(&root);
        let again = parse_xml(&text).unwrap();
        assert_eq!(root, again);
        assert!(text.contains("a &amp; b\nline2</s>"));
    }

    #[test]
    fn rejects_malformed() {
        assert!(parse_xml("<a><b></a>").is_err());
        assert!(parse_xml("<a>").is_err());
        assert!(parse_xml("").is_err());
    }
}
