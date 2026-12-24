//! Lossless `.fsm` XStream XML reader/writer.
//!
//! The layout follows XStream's `PrettyPrintWriter` output produced by
//! `FSM.getxStream()` (2-space indentation, `<values></values>` for empty
//! strings, `<defaultDC>false</defaultDC>` on every state). Unknown attributes
//! and child elements on `<fsm>`, `<states>`, `<transitions>`, `<state>`,
//! `<transition>` and `<position>` are preserved.

use std::path::Path;

use digital_formats::xml::{XmlElement, XmlNode, escape_attr, escape_text, parse_xml};

use crate::error::FsmError;
use crate::model::{Fsm, State, Transition, Vec2};
use crate::svg::java_float;

/// Parses a `.fsm` document.
pub fn parse_fsm(xml: &str) -> Result<Fsm, FsmError> {
    let root = parse_xml(xml).map_err(|e| FsmError::invalid_file(e.to_string()))?;
    if root.name != "fsm" {
        return Err(FsmError::invalid_file(format!(
            "expected <fsm> root, found <{}>",
            root.name
        )));
    }

    let mut fsm = Fsm::new();
    fsm.extras.attrs = root.attrs.clone();

    let states_el = root.child("states");
    let transitions_el = root.child("transitions");

    if let Some(states_el) = states_el {
        fsm.states_extras.attrs = states_el.attrs.clone();
        for child in states_el.element_children() {
            if child.name == "state" {
                fsm.states.push(parse_state(child)?);
            } else {
                fsm.states_extras.children.push(child.clone());
            }
        }
    }

    if let Some(transitions_el) = transitions_el {
        fsm.transitions_extras.attrs = transitions_el.attrs.clone();
        for child in transitions_el.element_children() {
            if child.name == "transition" {
                fsm.transitions
                    .push(parse_transition(child, fsm.states.len())?);
            } else {
                fsm.transitions_extras.children.push(child.clone());
            }
        }
    }

    for child in root.element_children() {
        if child.name != "states" && child.name != "transitions" {
            fsm.extras.children.push(child.clone());
        }
    }

    fsm.finish_parse();
    Ok(fsm)
}

/// Loads a `.fsm` file from disk.
pub fn load_fsm(path: impl AsRef<Path>) -> Result<Fsm, FsmError> {
    let text = std::fs::read_to_string(path)?;
    parse_fsm(&text)
}

fn parse_f32(s: &str) -> Result<f32, FsmError> {
    let t = s.trim();
    match t {
        "Infinity" | "+Infinity" => Ok(f32::INFINITY),
        "-Infinity" => Ok(f32::NEG_INFINITY),
        "NaN" => Ok(f32::NAN),
        _ => t
            .parse::<f32>()
            .map_err(|e| FsmError::invalid_file(format!("invalid float '{t}': {e}"))),
    }
}

fn parse_i32(s: &str) -> Result<i32, FsmError> {
    let t = s.trim();
    t.parse::<i32>()
        .map_err(|e| FsmError::invalid_file(format!("invalid integer '{t}': {e}")))
}

fn parse_bool(s: &str) -> bool {
    s.trim().eq_ignore_ascii_case("true")
}

fn parse_position(el: &XmlElement) -> Result<(Vec2, Vec<(String, String)>), FsmError> {
    let x = match el.attr("x") {
        Some(v) => parse_f32(v)?,
        None => 0.0,
    };
    let y = match el.attr("y") {
        Some(v) => parse_f32(v)?,
        None => 0.0,
    };
    let extra_attrs = el
        .attrs
        .iter()
        .filter(|(k, _)| k != "x" && k != "y")
        .cloned()
        .collect();
    Ok((Vec2::new(x, y), extra_attrs))
}

fn parse_state(el: &XmlElement) -> Result<State, FsmError> {
    let mut state = State::default();
    state.extras.attrs = el.attrs.clone();
    for child in el.element_children() {
        match child.name.as_str() {
            "values" => state.values = child.text(),
            "position" => {
                let (pos, attrs) = parse_position(child)?;
                state.position = pos;
                state.position_attrs = attrs;
            }
            "number" => state.number = parse_i32(&child.text())?,
            "name" => state.name = child.text(),
            "radius" => state.radius = parse_i32(&child.text())?,
            "isInitial" => state.is_initial = parse_bool(&child.text()),
            "initialAngle" => state.initial_angle = parse_i32(&child.text())?,
            "defaultDC" => state.default_dc = parse_bool(&child.text()),
            _ => state.extras.children.push(child.clone()),
        }
    }
    Ok(state)
}

fn parse_reference(reference: &str) -> Result<usize, FsmError> {
    let r = reference.trim();
    let seg = r.rsplit('/').next().unwrap_or(r);
    if seg == "state" {
        return Ok(0);
    }
    if let Some(rest) = seg.strip_prefix("state[")
        && let Some(num) = rest.strip_suffix(']')
    {
        let n: usize = num
            .trim()
            .parse()
            .map_err(|_| FsmError::invalid_file(format!("invalid state reference '{r}'")))?;
        if n >= 1 {
            return Ok(n - 1);
        }
    }
    Err(FsmError::invalid_file(format!(
        "invalid state reference '{r}'"
    )))
}

fn parse_transition(el: &XmlElement, state_count: usize) -> Result<Transition, FsmError> {
    let mut t = Transition::new(0, 0, "");
    t.extras.attrs = el.attrs.clone();
    let mut from_found = false;
    let mut to_found = false;
    let mut condition_found = false;
    for child in el.element_children() {
        match child.name.as_str() {
            "values" => t.values = child.text(),
            "position" => {
                let (pos, attrs) = parse_position(child)?;
                t.position = pos;
                t.position_attrs = attrs;
            }
            "fromState" => {
                let r = child
                    .attr("reference")
                    .ok_or_else(|| FsmError::invalid_file("fromState without reference"))?;
                t.from = parse_reference(r)?;
                from_found = true;
            }
            "toState" => {
                let r = child
                    .attr("reference")
                    .ok_or_else(|| FsmError::invalid_file("toState without reference"))?;
                t.to = parse_reference(r)?;
                to_found = true;
            }
            "condition" => {
                t.condition = child.text();
                condition_found = true;
            }
            _ => t.extras.children.push(child.clone()),
        }
    }
    t.condition_missing = !condition_found;
    if !from_found || !to_found {
        return Err(FsmError::invalid_file(
            "transition without fromState/toState",
        ));
    }
    if t.from >= state_count || t.to >= state_count {
        return Err(FsmError::invalid_file(format!(
            "transition references state {} / {} but only {} states exist",
            t.from, t.to, state_count
        )));
    }
    Ok(t)
}

fn write_attrs(attrs: &[(String, String)], out: &mut String) {
    for (k, v) in attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(&escape_attr(v));
        out.push('"');
    }
}

fn write_extra_element(el: &XmlElement, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    out.push_str(&pad);
    out.push('<');
    out.push_str(&el.name);
    write_attrs(&el.attrs, out);
    if el.children.is_empty() {
        out.push_str("/>\n");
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
        out.push_str("</");
        out.push_str(&el.name);
        out.push_str(">\n");
    } else {
        out.push('\n');
        for n in &el.children {
            match n {
                XmlNode::Element(c) => write_extra_element(c, indent + 1, out),
                XmlNode::Text(t) => {
                    if !t.trim().is_empty() {
                        out.push_str(&"  ".repeat(indent + 1));
                        out.push_str(&escape_text(t));
                        out.push('\n');
                    }
                }
            }
        }
        out.push_str(&pad);
        out.push_str("</");
        out.push_str(&el.name);
        out.push_str(">\n");
    }
}

fn write_state(s: &State, out: &mut String) {
    out.push_str("    <state");
    write_attrs(&s.extras.attrs, out);
    out.push_str(">\n");
    out.push_str("      <values>");
    out.push_str(&escape_text(&s.values));
    out.push_str("</values>\n");
    out.push_str("      <position x=\"");
    out.push_str(&java_float(s.position.x));
    out.push_str("\" y=\"");
    out.push_str(&java_float(s.position.y));
    out.push('"');
    write_attrs(&s.position_attrs, out);
    out.push_str("/>\n");
    out.push_str(&format!("      <number>{}</number>\n", s.number));
    out.push_str("      <name>");
    out.push_str(&escape_text(&s.name));
    out.push_str("</name>\n");
    out.push_str(&format!("      <radius>{}</radius>\n", s.radius));
    out.push_str(&format!("      <isInitial>{}</isInitial>\n", s.is_initial));
    out.push_str(&format!(
        "      <initialAngle>{}</initialAngle>\n",
        s.initial_angle
    ));
    out.push_str(&format!("      <defaultDC>{}</defaultDC>\n", s.default_dc));
    for child in &s.extras.children {
        write_extra_element(child, 3, out);
    }
    out.push_str("    </state>\n");
}

fn state_reference(index: usize) -> String {
    if index == 0 {
        "../../../states/state".to_string()
    } else {
        format!("../../../states/state[{}]", index + 1)
    }
}

fn write_transition(t: &Transition, out: &mut String) {
    out.push_str("    <transition");
    write_attrs(&t.extras.attrs, out);
    out.push_str(">\n");
    out.push_str("      <values>");
    out.push_str(&escape_text(&t.values));
    out.push_str("</values>\n");
    out.push_str("      <position x=\"");
    out.push_str(&java_float(t.position.x));
    out.push_str("\" y=\"");
    out.push_str(&java_float(t.position.y));
    out.push('"');
    write_attrs(&t.position_attrs, out);
    out.push_str("/>\n");
    out.push_str(&format!(
        "      <fromState reference=\"{}\"/>\n",
        state_reference(t.from)
    ));
    out.push_str(&format!(
        "      <toState reference=\"{}\"/>\n",
        state_reference(t.to)
    ));
    if !t.condition_missing {
        out.push_str("      <condition>");
        out.push_str(&escape_text(&t.condition));
        out.push_str("</condition>\n");
    }
    for child in &t.extras.children {
        write_extra_element(child, 3, out);
    }
    out.push_str("    </transition>\n");
}

impl Fsm {
    /// Parses a `.fsm` document (alias for [`parse_fsm`]).
    pub fn parse(xml: &str) -> Result<Fsm, FsmError> {
        parse_fsm(xml)
    }

    /// Loads a `.fsm` file (alias for [`load_fsm`]).
    pub fn load(path: impl AsRef<Path>) -> Result<Fsm, FsmError> {
        load_fsm(path)
    }

    /// Serialises the FSM in XStream's `.fsm` format.
    pub fn to_xml(&self) -> String {
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
        out.push_str("<fsm");
        write_attrs(&self.extras.attrs, &mut out);
        out.push_str(">\n");

        out.push_str("  <states");
        write_attrs(&self.states_extras.attrs, &mut out);
        if self.states.is_empty() && self.states_extras.children.is_empty() {
            out.push_str("/>\n");
        } else {
            out.push_str(">\n");
            for s in &self.states {
                write_state(s, &mut out);
            }
            for child in &self.states_extras.children {
                write_extra_element(child, 2, &mut out);
            }
            out.push_str("  </states>\n");
        }

        out.push_str("  <transitions");
        write_attrs(&self.transitions_extras.attrs, &mut out);
        if self.transitions.is_empty() && self.transitions_extras.children.is_empty() {
            out.push_str("/>\n");
        } else {
            out.push_str(">\n");
            for t in &self.transitions {
                write_transition(t, &mut out);
            }
            for child in &self.transitions_extras.children {
                write_extra_element(child, 2, &mut out);
            }
            out.push_str("  </transitions>\n");
        }

        for child in &self.extras.children {
            write_extra_element(child, 1, &mut out);
        }
        out.push_str("</fsm>");
        out
    }

    /// Writes the FSM to `path`.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), FsmError> {
        std::fs::write(path, self.to_xml())?;
        Ok(())
    }
}

/// Convenience wrapper around [`Fsm::to_xml`].
pub fn fsm_to_xml(fsm: &Fsm) -> String {
    fsm.to_xml()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_writes_minimal_fsm() {
        let xml = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<fsm>\n  <states>\n    <state>\n      <values>R=1</values>\n      <position x=\"0.0\" y=\"0.0\"/>\n      <number>0</number>\n      <name>red</name>\n      <radius>70</radius>\n      <isInitial>true</isInitial>\n      <initialAngle>12</initialAngle>\n    </state>\n  </states>\n  <transitions/>\n</fsm>";
        let fsm = parse_fsm(xml).unwrap();
        assert_eq!(fsm.states.len(), 1);
        assert_eq!(fsm.states[0].name, "red");
        assert!(fsm.states[0].is_initial);
        let out = fsm.to_xml();
        assert!(out.contains("<defaultDC>false</defaultDC>"));
        let again = parse_fsm(&out).unwrap();
        assert_eq!(fsm, again);
    }

    #[test]
    fn preserves_unknown_fields() {
        let xml = r#"<fsm custom="root">
  <states extra="s">
    <state foo="bar">
      <values>R=1</values>
      <position x="1.5" y="-2.5" unit="px"/>
      <number>0</number>
      <name>red</name>
      <radius>70</radius>
      <isInitial>true</isInitial>
      <initialAngle>12</initialAngle>
      <futureField>hello</futureField>
    </state>
  </states>
  <transitions>
    <transition t="1">
      <values></values>
      <position x="0.0" y="0.0"/>
      <fromState reference="../../../states/state"/>
      <toState reference="../../../states/state"/>
      <condition></condition>
      <futureTrans>42</futureTrans>
    </transition>
  </transitions>
  <futureRoot><nested a="b">text</nested></futureRoot>
</fsm>"#;
        let fsm = parse_fsm(xml).unwrap();
        assert_eq!(fsm.extras.attrs, vec![("custom".into(), "root".into())]);
        assert_eq!(
            fsm.states[0].extras.attrs,
            vec![("foo".into(), "bar".into())]
        );
        assert_eq!(
            fsm.states[0].position_attrs,
            vec![("unit".into(), "px".into())]
        );
        assert_eq!(fsm.states[0].extras.children.len(), 1);
        assert_eq!(fsm.transitions[0].extras.children.len(), 1);
        assert_eq!(fsm.extras.children.len(), 1);
        let out = fsm.to_xml();
        assert!(out.contains("custom=\"root\""));
        assert!(out.contains("foo=\"bar\""));
        assert!(out.contains("unit=\"px\""));
        assert!(out.contains("<futureField>hello</futureField>"));
        assert!(out.contains("<futureTrans>42</futureTrans>"));
        assert!(out.contains("<futureRoot>"));
        let again = parse_fsm(&out).unwrap();
        assert_eq!(fsm, again);
    }

    #[test]
    fn rejects_invalid_documents() {
        assert!(parse_fsm("<circuit/>").is_err());
        assert!(
            parse_fsm("<fsm><states><state><number>x</number></state></states></fsm>").is_err()
        );
        assert!(parse_fsm("<fsm><states/><transitions><transition><fromState reference=\"../../../states/state\"/><toState reference=\"../../../states/state\"/></transition></transitions></fsm>").is_err());
    }
}
