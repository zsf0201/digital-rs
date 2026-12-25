//! Typed view over a `.dig` document plus lossless raw editing.
//!
//! [`DigFile`] owns the parsed XStream XML tree; writing it back emits the
//! complete tree (including unknown XStream types and attributes). The typed
//! [`CircuitData`] view extracts circuit attributes, visual elements, wires
//! and embedded test cases, resolving XStream `reference="..."` attributes.

use crate::xml::{XmlElement, XmlError, parse_xml, write_xml};
use digital_core::attrs::{AttrValue, Attrs};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct DigFile {
    pub root: XmlElement,
    pub origin: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DigElement {
    pub element_name: String,
    pub attributes: Attrs,
    pub pos: (i64, i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DigWire {
    pub p1: (i64, i64),
    pub p2: (i64, i64),
}

#[derive(Clone, Debug)]
pub struct TestCaseElement {
    pub label: String,
    pub enabled: bool,
    pub test_data: String,
    pub generic: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CircuitData {
    pub version: String,
    pub attributes: Attrs,
    pub elements: Vec<DigElement>,
    pub wires: Vec<DigWire>,
    pub origin: Option<PathBuf>,
}

// ---------------------------------------------------------------------------
// XStream reference resolution
// ---------------------------------------------------------------------------

/// Navigates a path like `visualElements/visualElement[3]/elementAttributes/entry/rotation`
/// from the root. Indices are 1-based among same-name siblings; omitted means 1.
fn navigate<'a>(root: &'a XmlElement, path: &[String]) -> Option<&'a XmlElement> {
    let mut cur = root;
    for seg in path {
        let (name, nth) = parse_segment(seg);
        let mut count = 0usize;
        let mut found = None;
        for c in cur.element_children() {
            if c.name == name {
                count += 1;
                if nth == 0 || count == nth {
                    found = Some(c);
                    break;
                }
            }
        }
        cur = found?;
    }
    Some(cur)
}

fn parse_segment(seg: &str) -> (&str, usize) {
    if let Some(open) = seg.find('[')
        && seg.ends_with(']')
    {
        let name = &seg[..open];
        let nth = seg[open + 1..seg.len() - 1].parse::<usize>().unwrap_or(0);
        return (name, nth);
    }
    (seg, 0)
}

fn resolve_reference<'a>(
    root: &'a XmlElement,
    base: &[String],
    r: &str,
) -> Option<(&'a XmlElement, Vec<String>)> {
    let mut path: Vec<String> = if r.starts_with('/') {
        Vec::new()
    } else {
        base.to_vec()
    };
    for seg in r.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            other => path.push(other.to_string()),
        }
    }
    let el = navigate(root, &path)?;
    Some((el, path))
}

/// Builds the path of each element child of `parent` (whose own path is `parent_path`).
fn child_paths(parent_path: &[String], parent: &XmlElement) -> Vec<Vec<String>> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut out = Vec::new();
    for c in parent.element_children() {
        let n = if let Some(e) = counts.iter_mut().find(|(n, _)| n == &c.name) {
            e.1 += 1;
            e.1
        } else {
            counts.push((c.name.clone(), 1));
            1
        };
        let mut p = parent_path.to_vec();
        p.push(format!("{}[{}]", c.name, n));
        out.push(p);
    }
    out
}

fn attr_value_resolved(el: &XmlElement, root: &XmlElement, path: &[String]) -> AttrValue {
    if let Some(r) = el.attr("reference")
        && let Some((target, tpath)) = resolve_reference(root, path, r)
    {
        return attr_value_resolved_raw(target, root, &tpath);
    }
    attr_value_resolved_raw(el, root, path)
}

fn attr_value_resolved_raw(el: &XmlElement, root: &XmlElement, path: &[String]) -> AttrValue {
    let kids = el.elements();
    if kids.is_empty() && el.attrs.is_empty() {
        AttrValue::Text(el.text())
    } else {
        let paths = child_paths(path, el);
        let mut children = Vec::with_capacity(kids.len());
        for (k, p) in kids.into_iter().zip(paths) {
            children.push(attr_value_resolved(k, root, &p));
        }
        let attrs: Vec<(String, String)> = el
            .attrs
            .iter()
            .filter(|(k, _)| k != "reference")
            .cloned()
            .collect();
        AttrValue::Tagged {
            tag: el.name.clone(),
            attrs,
            children,
            text: el.direct_text(),
        }
    }
}

/// Converts one XStream value element (without reference context).
pub fn attr_value_from_xml(el: &XmlElement) -> AttrValue {
    attr_value_resolved_raw(el, el, &[])
}

/// Reads an `<attributes>` / `<elementAttributes>` block (list of `<entry>`).
pub fn read_attrs_block(block: &XmlElement) -> Attrs {
    let mut attrs = Attrs::new();
    for entry in block.element_children().filter(|e| e.name == "entry") {
        let parts: Vec<&XmlElement> = entry.elements();
        if parts.len() < 2 {
            continue;
        }
        let key = parts[0].deep_text().trim().to_string();
        if key.is_empty() {
            continue;
        }
        attrs.insert(key, attr_value_from_xml(parts[1]));
    }
    attrs
}

fn attr_value_plain(el: &XmlElement) -> AttrValue {
    let kids = el.elements();
    if kids.is_empty() && el.attrs.is_empty() {
        AttrValue::Text(el.text())
    } else {
        let mut children = Vec::with_capacity(kids.len());
        for k in kids {
            children.push(attr_value_plain(k));
        }
        let attrs: Vec<(String, String)> = el
            .attrs
            .iter()
            .filter(|(k, _)| k != "reference")
            .cloned()
            .collect();
        AttrValue::Tagged {
            tag: el.name.clone(),
            attrs,
            children,
            text: el.direct_text(),
        }
    }
}

fn read_attrs_plain(block: &XmlElement) -> Attrs {
    let mut attrs = Attrs::new();
    for entry in block.element_children().filter(|e| e.name == "entry") {
        let parts: Vec<&XmlElement> = entry.elements();
        if parts.len() < 2 {
            continue;
        }
        let key = parts[0].deep_text().trim().to_string();
        if key.is_empty() {
            continue;
        }
        attrs.insert(key, attr_value_plain(parts[1]));
    }
    attrs
}

fn has_reference(el: &XmlElement) -> bool {
    el.attrs.iter().any(|(k, _)| k == "reference") || el.element_children().any(has_reference)
}

fn read_attrs_resolved(block: &XmlElement, root: &XmlElement, block_path: &[String]) -> Attrs {
    let mut attrs = Attrs::new();
    let entries = block.elements();
    let epaths = child_paths(block_path, block);
    for (entry, epath) in entries.iter().zip(epaths) {
        if entry.name != "entry" {
            continue;
        }
        let parts: Vec<&XmlElement> = entry.elements();
        if parts.len() < 2 {
            continue;
        }
        let key = parts[0].deep_text().trim().to_string();
        if key.is_empty() {
            continue;
        }
        // path of parts[1] within the entry (second child element)
        let mut val_path = epath.clone();
        let mut count = 0usize;
        for c in entry.element_children() {
            count += 1;
            if std::ptr::eq(c, parts[1]) {
                val_path.push(format!("{}[{}]", c.name, count));
                break;
            }
        }
        attrs.insert(key, attr_value_resolved(parts[1], root, &val_path));
    }
    attrs
}

impl DigFile {
    pub fn parse(text: &str, origin: Option<&Path>) -> Result<Self, XmlError> {
        let root = parse_xml(text)?;
        if root.name != "circuit" {
            return Err(XmlError {
                message: format!("expected <circuit> root, found <{}>", root.name),
                offset: 0,
            });
        }
        Ok(DigFile {
            root,
            origin: origin.map(|p| p.to_path_buf()),
        })
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{} ({e})", path.display()))?;
        let text = String::from_utf8(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text, Some(path)).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn to_xml(&self) -> String {
        write_xml(&self.root)
    }

    pub fn circuit(&self) -> CircuitData {
        let mut data = CircuitData {
            version: String::new(),
            attributes: Attrs::new(),
            elements: Vec::new(),
            wires: Vec::new(),
            origin: self.origin.clone(),
        };
        let root = &self.root;
        let resolve = has_reference(root);
        let top_kids = root.elements();
        let top_paths = if resolve {
            child_paths(&[], root)
        } else {
            Vec::new()
        };
        for (ti, child) in top_kids.iter().enumerate() {
            let cpath: &[String] = if resolve { &top_paths[ti] } else { &[] };
            match child.name.as_str() {
                "version" => data.version = child.text().trim().to_string(),
                "attributes" => {
                    data.attributes = if resolve {
                        read_attrs_resolved(child, root, cpath)
                    } else {
                        read_attrs_plain(child)
                    };
                }
                "visualElements" => {
                    let vis = child.elements();
                    let vpaths = if resolve {
                        child_paths(cpath, child)
                    } else {
                        Vec::new()
                    };
                    for (vi, ve) in vis.iter().enumerate() {
                        if ve.name != "visualElement" {
                            continue;
                        }
                        let vpath: &[String] = if resolve { &vpaths[vi] } else { &[] };
                        let mut element_name = String::new();
                        let mut attributes = Attrs::new();
                        let mut pos = (0i64, 0i64);
                        let ve_kids = ve.elements();
                        let ve_paths = if resolve {
                            child_paths(vpath, ve)
                        } else {
                            Vec::new()
                        };
                        for (ki, k) in ve_kids.iter().enumerate() {
                            let kpath: &[String] = if resolve { &ve_paths[ki] } else { &[] };
                            match k.name.as_str() {
                                "elementName" => element_name = k.text().trim().to_string(),
                                "elementAttributes" => {
                                    attributes = if resolve {
                                        read_attrs_resolved(k, root, kpath)
                                    } else {
                                        read_attrs_plain(k)
                                    };
                                }
                                "pos" => {
                                    pos = (
                                        k.attr_i64("x").unwrap_or(0),
                                        k.attr_i64("y").unwrap_or(0),
                                    );
                                }
                                _ => {}
                            }
                        }
                        data.elements.push(DigElement {
                            element_name,
                            attributes,
                            pos,
                        });
                    }
                }
                "wires" => {
                    for w in child.element_children().filter(|e| e.name == "wire") {
                        let p1 = w.child("p1");
                        let p2 = w.child("p2");
                        if let (Some(p1), Some(p2)) = (p1, p2)
                            && let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
                                p1.attr_i64("x"),
                                p1.attr_i64("y"),
                                p2.attr_i64("x"),
                                p2.attr_i64("y"),
                            )
                        {
                            data.wires.push(DigWire {
                                p1: (x1, y1),
                                p2: (x2, y2),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        data
    }
}

impl CircuitData {
    /// Embedded `Testcase` elements (Java `Circuit.getTestCases()`, only enabled ones).
    pub fn test_cases(&self) -> Vec<TestCaseElement> {
        let mut out = Vec::new();
        for e in &self.elements {
            if e.element_name != "Testcase" {
                continue;
            }
            let enabled = e.attributes.bool_or("enabled", true);
            if !enabled {
                continue;
            }
            let label = e.attributes.label();
            let test_data = e
                .attributes
                .get("Testdata")
                .map(|v| v.deep_text())
                .unwrap_or_default();
            let generic = e.attributes.get("generic").map(|v| v.deep_text());
            out.push(TestCaseElement {
                label,
                enabled,
                test_data,
                generic,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fulladder_like_doc() {
        let x = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes>
    <entry>
      <string>shapeType</string>
      <shapeType>CUSTOM</shapeType>
    </entry>
  </attributes>
  <visualElements>
    <visualElement>
      <elementName>And</elementName>
      <elementAttributes>
        <entry>
          <string>Label</string>
          <string>G1</string>
        </entry>
      </elementAttributes>
      <pos x="600" y="240"/>
    </visualElement>
    <visualElement>
      <elementName>Testcase</elementName>
      <elementAttributes>
        <entry>
          <string>Testdata</string>
          <testData>
            <dataString>A B Y
0 0 0
1 1 1
</dataString>
          </testData>
        </entry>
      </elementAttributes>
      <pos x="100" y="100"/>
    </visualElement>
  </visualElements>
  <wires>
    <wire>
      <p1 x="0" y="0"/>
      <p2 x="20" y="0"/>
    </wire>
  </wires>
  <measurementOrdering/>
</circuit>"#;
        let f = DigFile::parse(x, None).unwrap();
        let c = f.circuit();
        assert_eq!(c.version, "1");
        assert_eq!(c.elements[0].element_name, "And");
        assert_eq!(c.elements[0].attributes.label(), "G1");
        assert_eq!(c.wires[0].p2, (20, 0));
        let tests = c.test_cases();
        assert_eq!(tests.len(), 1);
        assert_eq!(tests[0].test_data, "A B Y\n0 0 0\n1 1 1\n");
        let round = DigFile::parse(&f.to_xml(), None).unwrap();
        assert_eq!(round.root, f.root);
    }

    #[test]
    fn resolves_xstream_rotation_reference() {
        let x = r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>Not</elementName><elementAttributes>
<entry><string>rotation</string><rotation rotation="3"/></entry>
</elementAttributes><pos x="220" y="140"/></visualElement>
<visualElement><elementName>Not</elementName><elementAttributes>
<entry><string>rotation</string><rotation reference="../../../../visualElement[1]/elementAttributes/entry/rotation"/></entry>
</elementAttributes><pos x="280" y="140"/></visualElement>
</visualElements></circuit>"#;
        let f = DigFile::parse(x, None).unwrap();
        let c = f.circuit();
        assert_eq!(c.elements[0].attributes.rotation(), 3);
        assert_eq!(c.elements[1].attributes.rotation(), 3);
    }

    #[test]
    fn plain_circuit_path_matches_attrs_block_without_references() {
        let x = r#"<circuit><version>1</version><attributes>
<entry><string>shapeType</string><shapeType>CUSTOM</shapeType></entry>
</attributes><visualElements>
<visualElement><elementName>And</elementName><elementAttributes>
<entry><string>Label</string><string>G1</string></entry>
<entry><string>rotation</string><rotation rotation="1"/></entry>
</elementAttributes><pos x="100" y="80"/></visualElement>
</visualElements><wires><wire><p1 x="0" y="0"/><p2 x="40" y="0"/></wire></wires></circuit>"#;
        let f = DigFile::parse(x, None).unwrap();
        assert!(!has_reference(&f.root));
        let c = f.circuit();
        assert_eq!(c.version, "1");
        assert_eq!(c.elements.len(), 1);
        assert_eq!(c.elements[0].element_name, "And");
        assert_eq!(c.elements[0].pos, (100, 80));
        assert_eq!(c.elements[0].attributes.label(), "G1");
        assert_eq!(c.elements[0].attributes.rotation(), 1);
        assert_eq!(
            c.wires,
            vec![DigWire {
                p1: (0, 0),
                p2: (40, 0)
            }]
        );
        let attrs_block = f.root.child("attributes").unwrap();
        assert_eq!(c.attributes, read_attrs_block(attrs_block));
    }

    #[test]
    fn has_reference_finds_nested_references() {
        let x = r#"<circuit><visualElements><visualElement><elementAttributes>
<entry><string>rotation</string><rotation reference="../../../../visualElement[1]/elementAttributes/entry/rotation"/></entry>
</elementAttributes></visualElement></visualElements></circuit>"#;
        let f = DigFile::parse(x, None).unwrap();
        assert!(has_reference(&f.root));
    }
}
