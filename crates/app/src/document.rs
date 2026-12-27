//! Schematic document model backed by lossless `DigFile` XML.
//!
//! [`SchematicDocument`] keeps the XStream XML tree (`DigFile`) as the single
//! source of truth. Every mutation edits the XML tree in place (preserving
//! unknown elements, attributes and text), refreshes the cached [`CircuitData`]
//! view, marks the document dirty and records a root snapshot for undo/redo.
//!
//! Coordinate and index conventions:
//! - Coordinates are schematic grid coordinates (`i64`, matching `pos`/`p1`/`p2`
//!   `x`/`y` attributes in `.dig` files).
//! - Element and wire indices refer to positions in `circuit().elements` and
//!   `circuit().wires` (i.e. `visualElements/visualElement` and `wires/wire`).
//! - `remove_elements` removes only the requested elements; wires are left
//!   untouched and are removed separately via `remove_wires`.
//! - Errors are returned as `Result<_, String>`. Out-of-bounds indices fail
//!   atomically without mutating XML, `dirty`, the cache, or the undo stacks.

use digital_components::pins::{PinDir, element_pins};
use digital_core::attrs::AttrValue;
use digital_formats::xml::{XmlElement, XmlNode};
use digital_formats::{CircuitData, DigElement, DigFile, DigWire};
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum number of undo snapshots retained in memory.
const MAX_UNDO_DEPTH: usize = 200;

/// Default offset applied by [`SchematicDocument::duplicate`].
pub const DUPLICATE_OFFSET: (i64, i64) = (40, 40);

/// Error returned by edit APIs while the circuit's `lockedMode` is set.
pub const LOCKED_ERROR: &str = "circuit is locked";

/// Sentinel returned by [`SchematicDocument::add_element`] when the circuit is
/// locked (use [`SchematicDocument::try_add_element`] to distinguish errors).
pub const LOCKED_ELEMENT_INDEX: usize = usize::MAX;

/// Pure-data clipboard fragment holding copied elements and internal wires.
///
/// Wire endpoints and element positions keep their original schematic
/// coordinates; `paste` translates both by the caller-provided offset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipboardFragment {
    pub elements: Vec<DigElement>,
    pub wires: Vec<DigWire>,
}

impl ClipboardFragment {
    /// Parses a clipboard fragment from a `.dig` XML document (all elements
    /// plus their internal wires).
    pub fn from_xml(xml: &str) -> Result<Self, String> {
        let doc = SchematicDocument::from_xml(xml)?;
        let indices: Vec<usize> = (0..doc.circuit().elements.len()).collect();
        Ok(doc.copy_selection(&indices))
    }

    /// Serializes the fragment as a standalone `.dig` XML document.
    pub fn to_xml(&self) -> String {
        let mut doc = SchematicDocument::new_empty();
        doc.paste(self, (0, 0));
        doc.to_xml()
    }
}

struct Snapshot {
    root: XmlElement,
    dirty: bool,
}

/// Lossless schematic document model.
/// Parses clipboard text as a `.dig` circuit (Java `menu_insertAsNew` /
/// `CircuitTransferable`). Returns an error when the text is not a valid
/// circuit document.
pub fn parse_clipboard_circuit(text: &str) -> Result<DigFile, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("clipboard is empty".to_string());
    }
    let file = DigFile::parse(trimmed, None).map_err(|e| e.to_string())?;
    let circuit = file.circuit();
    if circuit.elements.is_empty() && circuit.wires.is_empty() {
        return Err("clipboard contains no importable data".to_string());
    }
    Ok(file)
}

/// One parsed label with a trailing number (`A1` → class `(element, "A")`,
/// number `1`), mirroring Java `CopiedElementLabelRenamer.LabelInstance`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelInstance {
    pub element_name: String,
    pub prefix: String,
    pub number: u32,
}

impl LabelInstance {
    pub fn parse(element_name: &str, label: &str) -> Option<Self> {
        if label.is_empty() {
            return None;
        }
        let bytes = label.as_bytes();
        if !bytes[bytes.len() - 1].is_ascii_digit() {
            return None;
        }
        let mut pos = label.len();
        let mut number: u32 = 0;
        let mut base: u32 = 1;
        while pos > 0 && bytes[pos - 1].is_ascii_digit() {
            pos -= 1;
            number += u32::from(bytes[pos] - b'0') * base;
            base = base.saturating_mul(10);
        }
        Some(Self {
            element_name: element_name.to_string(),
            prefix: label[..pos].to_string(),
            number,
        })
    }

    pub fn label(&self, number: u32) -> String {
        format!("{}{}", self.prefix, number)
    }
}

/// Java `CopiedElementLabelRenamer`: renames labels of copied elements that
/// collide with labels already present in the circuit.
pub fn rename_copied_labels(elements: &mut [DigElement], existing: &[DigElement]) {
    use std::collections::{HashMap, HashSet};
    let mut present: HashMap<(String, String), (HashSet<u32>, u32)> = HashMap::new();
    for el in existing {
        let label = el.attributes.string("Label");
        if let Some(li) = LabelInstance::parse(&el.element_name, &label) {
            let entry = present
                .entry((li.element_name.clone(), li.prefix.clone()))
                .or_insert_with(|| (HashSet::new(), 0));
            entry.0.insert(li.number);
            entry.1 = entry.1.max(li.number);
        }
    }
    let mut insert_min: HashMap<(String, String), u32> = HashMap::new();
    for el in elements.iter() {
        let label = el.attributes.string("Label");
        if let Some(li) = LabelInstance::parse(&el.element_name, &label) {
            let key = (li.element_name.clone(), li.prefix.clone());
            let entry = insert_min.entry(key).or_insert(li.number);
            *entry = (*entry).min(li.number);
        }
    }
    for el in elements.iter_mut() {
        if !el.attributes.string("PinNumber").is_empty() {
            continue;
        }
        let label = el.attributes.string("Label");
        let Some(li) = LabelInstance::parse(&el.element_name, &label) else {
            continue;
        };
        let key = (li.element_name.clone(), li.prefix.clone());
        let Some((numbers, max_avail)) = present.get(&key) else {
            continue;
        };
        if !numbers.contains(&li.number) {
            continue;
        }
        let min_to_insert = insert_min.get(&key).copied().unwrap_or(li.number);
        let delta = max_avail.saturating_sub(min_to_insert) + 1;
        let new_label = li.label(li.number + delta);
        el.attributes.insert("Label", AttrValue::Text(new_label));
    }
}

/// Element names that carry the `Blown` attribute (Java
/// `ElementLibrary.isProgrammable`).
pub const PROGRAMMABLE_ELEMENTS: [&str; 6] = [
    "Diode",
    "DiodeBackward",
    "DiodeForward",
    "FGNFET",
    "FGPFET",
    "Fuse",
];

/// True when `name` is a programmable element (diode, FGFET or fuse).
pub fn is_programmable_element(name: &str) -> bool {
    PROGRAMMABLE_ELEMENTS.contains(&name)
}

pub struct SchematicDocument {
    pub file: DigFile,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    circuit: CircuitData,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl SchematicDocument {
    /// Opens an existing `.dig` file from disk.
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = DigFile::read(path)?;
        Ok(Self::from_parts(file, Some(path.to_path_buf())))
    }

    /// Parses a `.dig` XML string into a clean (non-dirty, pathless) document.
    pub fn from_xml(text: &str) -> Result<Self, String> {
        let file = DigFile::parse(text, None).map_err(|e| e.to_string())?;
        Ok(Self::from_parts(file, None))
    }

    /// Creates an empty, valid Digital circuit document (`version`, `attributes`,
    /// `visualElements`, `wires`).
    pub fn new_empty() -> Self {
        let file = DigFile::parse(
            r#"<?xml version="1.0" encoding="utf-8"?><circuit><version>1</version><attributes/><visualElements/><wires/></circuit>"#,
            None,
        )
        .expect("static empty circuit XML must parse");
        Self::from_parts(file, None)
    }

    fn from_parts(file: DigFile, path: Option<PathBuf>) -> Self {
        let circuit = file.circuit();
        Self {
            file,
            path,
            dirty: false,
            circuit,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// Cached typed view, kept in sync after every mutation and undo/redo.
    pub fn circuit(&self) -> &CircuitData {
        &self.circuit
    }

    /// Alias of [`Self::circuit`].
    pub fn cached_circuit(&self) -> &CircuitData {
        &self.circuit
    }

    /// Serialises the complete XML tree (lossless round-trip).
    pub fn to_xml(&self) -> String {
        self.file.to_xml()
    }

    /// Returns true when the circuit's `lockedMode` attribute is set.
    ///
    /// Locked circuits reject structural edits (element/wire mutations,
    /// paste/duplicate, undo/redo) while simulation and circuit-level
    /// attributes remain available, matching Digital's `Keys.LOCKED_MODE`.
    pub fn is_locked(&self) -> bool {
        self.circuit.attributes.bool_or("lockedMode", false)
    }

    /// Sets or clears the circuit's `lockedMode` attribute (undoable).
    pub fn set_locked(&mut self, locked: bool) -> Result<(), String> {
        if self.is_locked() == locked {
            return Ok(());
        }
        self.set_circuit_attribute("lockedMode", AttrValue::Text(locked.to_string()))
    }

    /// Toggles the circuit's lock mode and returns the new state.
    pub fn toggle_locked(&mut self) -> Result<bool, String> {
        let next = !self.is_locked();
        self.set_locked(next)?;
        Ok(next)
    }

    /// Updates or inserts a circuit-level attribute in the root `<attributes>`
    /// block. Circuit attributes (including `lockedMode` and view bookmarks)
    /// are not structural edits and stay editable while the circuit is locked,
    /// matching Digital's circuit attribute dialog.
    pub fn set_circuit_attribute(&mut self, key: &str, value: AttrValue) -> Result<(), String> {
        if key.is_empty() {
            return Err("attribute key must not be empty".to_string());
        }
        if self.circuit.attributes.get(key) == Some(&value) {
            return Ok(());
        }
        self.begin_edit();
        let attrs = ensure_circuit_attrs_block(&mut self.file.root);
        upsert_entry(attrs, key, &value);
        self.finish_edit();
        Ok(())
    }

    /// Removes a circuit-level attribute from the root `<attributes>` block.
    pub fn remove_circuit_attribute(&mut self, key: &str) -> Result<(), String> {
        if key.is_empty() {
            return Err("attribute key must not be empty".to_string());
        }
        if self.circuit.attributes.get(key).is_none() {
            return Ok(());
        }
        self.begin_edit();
        if let Some(attrs) = circuit_attrs_mut_opt(&mut self.file.root) {
            attrs.children.retain(|node| {
                !(matches!(node, XmlNode::Element(entry)
                    if entry.name == "entry" && entry_key(entry).as_deref() == Some(key)))
            });
        }
        self.finish_edit();
        Ok(())
    }

    /// Atomically saves to the current path (`None` path is an error).
    pub fn save(&mut self) -> Result<(), String> {
        let path = self.path.clone().ok_or_else(|| {
            "cannot save document without a file path; use save_as() first".to_string()
        })?;
        self.save_to_path(&path)?;
        Ok(())
    }

    /// Atomically saves to `path` and adopts it as the current path.
    pub fn save_as(&mut self, path: &Path) -> Result<(), String> {
        self.save_to_path(path)?;
        self.path = Some(path.to_path_buf());
        self.refresh_origin();
        Ok(())
    }

    fn save_to_path(&mut self, path: &Path) -> Result<(), String> {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
        if let Some(dir) = parent {
            fs::create_dir_all(dir)
                .map_err(|e| format!("failed to create directory {}: {e}", dir.display()))?;
        }
        let tmp = temp_sibling_path(path);
        let text = self.file.to_xml();
        let mut created = false;
        let write_result = (|| -> Result<(), String> {
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)
                .map_err(|e| format!("failed to create {}: {e}", tmp.display()))?;
            created = true;
            f.write_all(text.as_bytes())
                .map_err(|e| format!("failed to write {}: {e}", tmp.display()))?;
            f.sync_all()
                .map_err(|e| format!("failed to flush {}: {e}", tmp.display()))?;
            drop(f);
            Ok(())
        })();
        if let Err(e) = write_result {
            if created {
                let _ = fs::remove_file(&tmp);
            }
            return Err(e);
        }

        if let Err(first_err) = fs::rename(&tmp, path) {
            // Some platforms refuse rename-over-existing (or another writer
            // recreated the target between remove and rename); retry a few
            // times, removing the old file each round (tmp is fsynced).
            let mut last_err = first_err;
            let mut moved = false;
            for _ in 0..8 {
                if path.exists() {
                    let _ = fs::remove_file(path);
                }
                match fs::rename(&tmp, path) {
                    Ok(()) => {
                        moved = true;
                        break;
                    }
                    Err(e) => {
                        last_err = e;
                        std::thread::yield_now();
                    }
                }
            }
            if !moved {
                let _ = fs::remove_file(&tmp);
                return Err(format!(
                    "failed to move {} to {}: {last_err}",
                    tmp.display(),
                    path.display()
                ));
            }
        }

        self.dirty = false;
        Ok(())
    }

    /// Moves the selected elements by `(dx, dy)` in schematic coordinates.
    /// Wire endpoints attached to the moved elements follow them so wires stay
    /// connected.
    pub fn move_elements(&mut self, indices: &[usize], dx: i64, dy: i64) -> Result<(), String> {
        let scene = digital_scene::Schematic::from_circuit(&self.circuit);
        let wires = scene.wire_attachments(indices);
        self.move_elements_with_wires(indices, &wires, dx, dy)
    }

    /// Moves elements and the attached wire endpoints by `(dx, dy)` as one
    /// undo step. `wires` holds `(wire_index, move_p1, move_p2)` flags, as
    /// returned by [`digital_scene::Schematic::wire_attachments`].
    pub fn move_elements_with_wires(
        &mut self,
        indices: &[usize],
        wires: &[(usize, bool, bool)],
        dx: i64,
        dy: i64,
    ) -> Result<(), String> {
        self.ensure_unlocked()?;
        let unique = self.checked_unique_element_indices(indices)?;
        let wire_count = self.circuit.wires.len();
        let mut unique_wires: Vec<(usize, bool, bool)> = Vec::new();
        for &(w, p1, p2) in wires {
            if w >= wire_count {
                return Err(format!("wire index {w} out of bounds"));
            }
            if let Some(existing) = unique_wires.iter_mut().find(|(i, _, _)| *i == w) {
                existing.1 |= p1;
                existing.2 |= p2;
            } else {
                unique_wires.push((w, p1, p2));
            }
        }
        if (unique.is_empty() && unique_wires.is_empty()) || (dx == 0 && dy == 0) {
            return Ok(());
        }
        self.begin_edit();
        for i in unique {
            let ve = self.element_node_mut(i).expect("validated element index");
            let pos = ensure_child(ve, "pos");
            let x = pos.attr_i64("x").unwrap_or(0);
            let y = pos.attr_i64("y").unwrap_or(0);
            set_attr(pos, "x", (x + dx).to_string());
            set_attr(pos, "y", (y + dy).to_string());
        }
        if !unique_wires.is_empty()
            && let Some(wires_el) = self.wires_container_mut_opt()
        {
            let mut seen = 0usize;
            for node in &mut wires_el.children {
                if let XmlNode::Element(w) = node
                    && w.name == "wire"
                {
                    if let Some(&(_, move_p1, move_p2)) =
                        unique_wires.iter().find(|(i, _, _)| *i == seen)
                    {
                        for (name, move_it) in [("p1", move_p1), ("p2", move_p2)] {
                            if !move_it {
                                continue;
                            }
                            let p = ensure_child(w, name);
                            let x = p.attr_i64("x").unwrap_or(0);
                            let y = p.attr_i64("y").unwrap_or(0);
                            set_attr(p, "x", (x + dx).to_string());
                            set_attr(p, "y", (y + dy).to_string());
                        }
                    }
                    seen += 1;
                }
            }
        }
        self.finish_edit();
        Ok(())
    }

    /// Rotates the given elements by one quarter turn and moves wire endpoints
    /// that sat on their pins to the rotated pin positions, so wires stay
    /// attached. Single undo step.
    pub fn rotate_elements(&mut self, indices: &[usize]) -> Result<(), String> {
        self.ensure_unlocked()?;
        let unique = self.checked_unique_element_indices(indices)?;
        if unique.is_empty() {
            return Ok(());
        }
        let mut moves: Vec<((i64, i64), (i64, i64))> = Vec::new();
        let mut rotations: Vec<(usize, u8)> = Vec::new();
        for &i in &unique {
            let el = &self.circuit.elements[i];
            let next = ((el.attributes.rotation() + 1).rem_euclid(4)) as u8;
            if let Ok(pins) = element_pins(el) {
                for pin in pins {
                    let dx = pin.pos.0 - el.pos.0;
                    let dy = pin.pos.1 - el.pos.1;
                    let np = (el.pos.0 + dy, el.pos.1 - dx);
                    if np != pin.pos {
                        moves.push((pin.pos, np));
                    }
                }
            }
            rotations.push((i, next));
        }
        self.begin_edit();
        for (i, next) in rotations {
            if let Some(ve) = self.element_node_mut(i) {
                let attrs = ensure_attrs_block(ve);
                upsert_entry(attrs, "rotation", &AttrValue::Text(next.to_string()));
            }
        }
        if !moves.is_empty()
            && let Some(wires_el) = self.wires_container_mut_opt()
        {
            for node in &mut wires_el.children {
                if let XmlNode::Element(w) = node
                    && w.name == "wire"
                {
                    for name in ["p1", "p2"] {
                        let p = ensure_child(w, name);
                        let x = p.attr_i64("x").unwrap_or(0);
                        let y = p.attr_i64("y").unwrap_or(0);
                        if let Some(&(_, (nx, ny))) = moves.iter().find(|(old, _)| *old == (x, y)) {
                            set_attr(p, "x", nx.to_string());
                            set_attr(p, "y", ny.to_string());
                        }
                    }
                }
            }
        }
        self.finish_edit();
        Ok(())
    }

    /// Sets the element's `Label` attribute. An empty label removes the `Label`
    /// entry (Digital's default empty label), which `circuit()` reads as `""`.
    pub fn set_element_label(&mut self, index: usize, label: &str) -> Result<(), String> {
        self.set_element_attribute(index, "Label", AttrValue::Text(label.to_string()))
    }

    /// Updates an existing `<entry>` for `key` in place (keeping its value tag
    /// and position, and replacing any stale `reference=` value), or appends
    /// a new XStream `<entry><string>key</string>{value}</entry>`.
    pub fn set_element_attribute(
        &mut self,
        index: usize,
        key: &str,
        value: AttrValue,
    ) -> Result<(), String> {
        self.ensure_unlocked()?;
        self.set_element_attribute_raw(index, key, value)
    }

    /// Like [`Self::set_element_attribute`] but bypasses the locked-mode guard
    /// (Java allows `P` programming even on locked circuits).
    fn set_element_attribute_raw(
        &mut self,
        index: usize,
        key: &str,
        value: AttrValue,
    ) -> Result<(), String> {
        if index >= self.element_count() {
            return Err(format!("element index {index} out of bounds"));
        }
        if key.is_empty() {
            return Err("attribute key must not be empty".to_string());
        }
        if key == "Label" && matches!(&value, AttrValue::Text(s) if s.is_empty()) {
            return self.remove_element_attribute_entry(index, "Label");
        }
        self.begin_edit();
        let ve = self
            .element_node_mut(index)
            .expect("validated element index");
        let attrs_block = ensure_attrs_block(ve);
        upsert_entry(attrs_block, key, &value);
        self.finish_edit();
        Ok(())
    }

    /// Toggles the `Blown` attribute of a programmable element (diode, FGFET,
    /// fuse) or `Closed` of a `Switch`, matching the Java `P` action (SIM-08).
    /// Returns the new state, or `None` when the element is not programmable.
    pub fn program_element(&mut self, index: usize) -> Result<Option<bool>, String> {
        if index >= self.element_count() {
            return Err(format!("element index {index} out of bounds"));
        }
        let name = self.circuit().elements[index].element_name.clone();
        if is_programmable_element(&name) {
            let blown = self.circuit().elements[index]
                .attributes
                .bool_or("Blown", false);
            let next = !blown;
            self.set_element_attribute_raw(index, "Blown", AttrValue::Text(next.to_string()))?;
            Ok(Some(next))
        } else if name == "Switch" {
            let closed = self.circuit().elements[index]
                .attributes
                .bool_or("Closed", false);
            let next = !closed;
            self.set_element_attribute_raw(index, "Closed", AttrValue::Text(next.to_string()))?;
            Ok(Some(next))
        } else {
            Ok(None)
        }
    }

    /// Restores every blown fuse/diode/FGFET to working order (Java
    /// `restoreAllFuses`). Returns the number of elements changed.
    pub fn restore_all_fuses(&mut self) -> Result<usize, String> {
        self.ensure_unlocked()?;
        let indices: Vec<usize> = self
            .circuit()
            .elements
            .iter()
            .enumerate()
            .filter(|(_, el)| {
                is_programmable_element(&el.element_name) && el.attributes.bool_or("Blown", false)
            })
            .map(|(i, _)| i)
            .collect();
        for &i in &indices {
            self.set_element_attribute_raw(i, "Blown", AttrValue::Text("false".to_string()))?;
        }
        Ok(indices.len())
    }

    /// Appends a new `<visualElement>` and returns its element index.
    /// Default `rotation` (0) and empty `Label` are omitted unless supplied in
    /// `attrs`. New elements are appended without touching existing wires.
    ///
    /// Returns [`LOCKED_ELEMENT_INDEX`] without mutating the document when the
    /// circuit is locked; use [`Self::try_add_element`] for an explicit error.
    pub fn add_element(
        &mut self,
        element_name: &str,
        pos: (i64, i64),
        attrs: &[(String, AttrValue)],
    ) -> usize {
        self.try_add_element(element_name, pos, attrs)
            .unwrap_or(LOCKED_ELEMENT_INDEX)
    }

    /// Fallible variant of [`Self::add_element`] that reports a locked circuit
    /// as an error instead of returning [`LOCKED_ELEMENT_INDEX`].
    pub fn try_add_element(
        &mut self,
        element_name: &str,
        pos: (i64, i64),
        attrs: &[(String, AttrValue)],
    ) -> Result<usize, String> {
        self.ensure_unlocked()?;
        self.begin_edit();
        let mut ve = XmlElement::new("visualElement");
        ve.children
            .push(XmlNode::Element(text_el("elementName", element_name)));
        let mut ea = XmlElement::new("elementAttributes");
        for (k, v) in attrs {
            if k == "Label" && matches!(v, AttrValue::Text(s) if s.is_empty()) {
                continue;
            }
            upsert_entry(&mut ea, k, v);
        }
        ve.children.push(XmlNode::Element(ea));
        let mut pos_el = XmlElement::new("pos");
        set_attr(&mut pos_el, "x", pos.0.to_string());
        set_attr(&mut pos_el, "y", pos.1.to_string());
        ve.children.push(XmlNode::Element(pos_el));

        self.ensure_visual_elements()
            .children
            .push(XmlNode::Element(ve));
        self.finish_edit();
        Ok(self.element_count() - 1)
    }

    /// Removes the specified elements (only elements; wires are untouched).
    pub fn remove_elements(&mut self, indices: &[usize]) -> Result<(), String> {
        self.ensure_unlocked()?;
        let unique = self.checked_unique_element_indices(indices)?;
        if unique.is_empty() {
            return Ok(());
        }
        let targets: BTreeSet<usize> = unique.into_iter().collect();
        self.begin_edit();
        if let Some(vis) = self.visual_elements_mut_opt() {
            let mut seen = 0usize;
            vis.children.retain(|node| {
                if let XmlNode::Element(e) = node
                    && e.name == "visualElement"
                {
                    let keep = !targets.contains(&seen);
                    seen += 1;
                    return keep;
                }
                true
            });
        }
        self.finish_edit();
        Ok(())
    }

    /// Removes wires by their index in `circuit().wires`.
    pub fn remove_wires(&mut self, wire_indices: &[usize]) -> Result<(), String> {
        self.ensure_unlocked()?;
        let count = self.circuit.wires.len();
        let mut unique: Vec<usize> = Vec::new();
        for &i in wire_indices {
            if i >= count {
                return Err(format!("wire index {i} out of bounds (len {count})"));
            }
            if !unique.contains(&i) {
                unique.push(i);
            }
        }
        if unique.is_empty() {
            return Ok(());
        }
        let targets: BTreeSet<usize> = unique.into_iter().collect();
        self.begin_edit();
        if let Some(wires_el) = self.wires_container_mut_opt() {
            let mut seen = 0usize;
            wires_el.children.retain(|node| {
                if let XmlNode::Element(w) = node
                    && w.name == "wire"
                {
                    let keep = !targets.contains(&seen);
                    seen += 1;
                    return keep;
                }
                true
            });
        }
        self.finish_edit();
        Ok(())
    }

    /// Appends a `<wire>` and returns its wire index.
    ///
    /// Returns `None` (without side effects, dirty flag, or undo entry) for
    /// zero-length wires (`p1 == p2`) or exact duplicates of an existing wire
    /// (in either endpoint direction). Otherwise returns `Some(index)`.
    pub fn add_wire(&mut self, p1: (i64, i64), p2: (i64, i64)) -> Option<usize> {
        if self.is_locked() || p1 == p2 {
            return None;
        }
        if self
            .circuit
            .wires
            .iter()
            .any(|w| (w.p1 == p1 && w.p2 == p2) || (w.p1 == p2 && w.p2 == p1))
        {
            return None;
        }
        self.begin_edit();
        self.ensure_wires_container()
            .children
            .push(XmlNode::Element(make_wire_xml(p1, p2)));
        self.finish_edit();
        Some(self.circuit.wires.len() - 1)
    }

    /// Updates both endpoints of wire `index`.
    pub fn update_wire_endpoints(
        &mut self,
        index: usize,
        p1: (i64, i64),
        p2: (i64, i64),
    ) -> Result<(), String> {
        self.ensure_unlocked()?;
        if index >= self.circuit.wires.len() {
            return Err(format!("wire index {index} out of bounds"));
        }
        if p1 == p2 {
            return Err("wire endpoints must differ (zero-length wire)".to_string());
        }
        let current = self.circuit.wires[index];
        if current.p1 == p1 && current.p2 == p2 {
            return Ok(());
        }
        self.begin_edit();
        if let Some(wires) = self.wires_container_mut_opt() {
            let mut seen = 0usize;
            for node in &mut wires.children {
                if let XmlNode::Element(w) = node
                    && w.name == "wire"
                {
                    if seen == index {
                        let p1_el = ensure_child(w, "p1");
                        set_attr(p1_el, "x", p1.0.to_string());
                        set_attr(p1_el, "y", p1.1.to_string());
                        let p2_el = ensure_child(w, "p2");
                        set_attr(p2_el, "x", p2.0.to_string());
                        set_attr(p2_el, "y", p2.1.to_string());
                        break;
                    }
                    seen += 1;
                }
            }
        }
        self.finish_edit();
        Ok(())
    }

    /// Moves every wire endpoint at `from` to `to` in one undo step.
    ///
    /// Used when dragging a wire corner or junction: all wires meeting at the
    /// dragged point stay connected. Wires that would become zero-length are
    /// removed. Returns the number of affected wires.
    pub fn move_wire_point(&mut self, from: (i64, i64), to: (i64, i64)) -> Result<usize, String> {
        self.ensure_unlocked()?;
        if from == to {
            return Ok(0);
        }
        let mut updates: Vec<WireUpdate> = Vec::new();
        let mut remove: Vec<usize> = Vec::new();
        for (i, w) in self.circuit.wires.iter().enumerate() {
            let np1 = if w.p1 == from { to } else { w.p1 };
            let np2 = if w.p2 == from { to } else { w.p2 };
            if np1 == w.p1 && np2 == w.p2 {
                continue;
            }
            if np1 == np2 {
                remove.push(i);
            } else {
                updates.push((i, np1, np2));
            }
        }
        if updates.is_empty() && remove.is_empty() {
            return Ok(0);
        }
        let affected = updates.len() + remove.len();
        self.begin_edit();
        self.apply_wire_updates(&updates, &remove);
        self.finish_edit();
        Ok(affected)
    }

    /// Translates wire `index` by `(dx, dy)` in one undo step.
    ///
    /// Other wire endpoints coinciding with the moved wire's endpoints move
    /// along, so corners and junctions stay connected while dragging a wire.
    pub fn move_wire(&mut self, index: usize, dx: i64, dy: i64) -> Result<(), String> {
        self.ensure_unlocked()?;
        if index >= self.circuit.wires.len() {
            return Err(format!("wire index {index} out of bounds"));
        }
        if dx == 0 && dy == 0 {
            return Ok(());
        }
        let moved = self.circuit.wires[index];
        let mut updates: Vec<WireUpdate> = Vec::new();
        let mut remove: Vec<usize> = Vec::new();
        for (i, w) in self.circuit.wires.iter().enumerate() {
            let shift1 = i == index || w.p1 == moved.p1 || w.p1 == moved.p2;
            let shift2 = i == index || w.p2 == moved.p1 || w.p2 == moved.p2;
            let np1 = if shift1 {
                (w.p1.0 + dx, w.p1.1 + dy)
            } else {
                w.p1
            };
            let np2 = if shift2 {
                (w.p2.0 + dx, w.p2.1 + dy)
            } else {
                w.p2
            };
            if np1 == w.p1 && np2 == w.p2 {
                continue;
            }
            if np1 == np2 {
                remove.push(i);
            } else {
                updates.push((i, np1, np2));
            }
        }
        if updates.is_empty() && remove.is_empty() {
            return Ok(());
        }
        self.begin_edit();
        self.apply_wire_updates(&updates, &remove);
        self.finish_edit();
        Ok(())
    }

    fn apply_wire_updates(&mut self, updates: &[WireUpdate], remove: &[usize]) {
        if let Some(wires) = self.wires_container_mut_opt() {
            let mut seen = 0usize;
            for node in &mut wires.children {
                if let XmlNode::Element(w) = node
                    && w.name == "wire"
                {
                    if let Some((_, np1, np2)) = updates.iter().find(|(i, _, _)| *i == seen) {
                        let p1_el = ensure_child(w, "p1");
                        set_attr(p1_el, "x", np1.0.to_string());
                        set_attr(p1_el, "y", np1.1.to_string());
                        let p2_el = ensure_child(w, "p2");
                        set_attr(p2_el, "x", np2.0.to_string());
                        set_attr(p2_el, "y", np2.1.to_string());
                    }
                    seen += 1;
                }
            }
            if !remove.is_empty() {
                let mut seen = 0usize;
                wires.children.retain(|node| {
                    if let XmlNode::Element(w) = node
                        && w.name == "wire"
                    {
                        let keep = !remove.contains(&seen);
                        seen += 1;
                        return keep;
                    }
                    true
                });
            }
        }
    }

    /// Splits wire `index` at `point` into two segments.
    ///
    /// The original wire keeps its XML node and becomes `(p1, point)`; a new
    /// wire `(point, p2)` is appended and its index returned. Returns `None`
    /// when the circuit is locked, `index` is out of bounds, or `point`
    /// coincides with an endpoint (zero-length segment). The edit is a single
    /// undo step and leaves the original wire's XML intact.
    pub fn split_wire(&mut self, index: usize, point: (i64, i64)) -> Option<usize> {
        if self.is_locked() {
            return None;
        }
        let wire = *self.circuit.wires.get(index)?;
        if point == wire.p1 || point == wire.p2 {
            return None;
        }
        self.begin_edit();
        if let Some(wires) = self.wires_container_mut_opt() {
            let mut seen = 0usize;
            for node in &mut wires.children {
                if let XmlNode::Element(w) = node
                    && w.name == "wire"
                {
                    if seen == index {
                        let p2_el = ensure_child(w, "p2");
                        set_attr(p2_el, "x", point.0.to_string());
                        set_attr(p2_el, "y", point.1.to_string());
                        break;
                    }
                    seen += 1;
                }
            }
            wires
                .children
                .push(XmlNode::Element(make_wire_xml(point, wire.p2)));
        }
        self.finish_edit();
        Some(self.circuit.wires.len() - 1)
    }

    /// Merges two collinear, touching or overlapping wires into one.
    ///
    /// The lower-index wire is kept and updated to the merged endpoints; the
    /// other wire is removed. Returns the surviving wire index, or `None` when
    /// the circuit is locked, indices are invalid/equal, or the wires are not
    /// collinear and adjacent. Single undo step.
    pub fn merge_wires(&mut self, a: usize, b: usize) -> Option<usize> {
        if self.is_locked() || a == b {
            return None;
        }
        let wa = *self.circuit.wires.get(a)?;
        let wb = *self.circuit.wires.get(b)?;
        let (p1, p2) = merge_wire_segments((wa.p1, wa.p2), (wb.p1, wb.p2))?;
        let (keep, remove) = if a < b { (a, b) } else { (b, a) };
        self.begin_edit();
        if let Some(wires) = self.wires_container_mut_opt() {
            let mut seen = 0usize;
            let mut keep_pos = None;
            let mut remove_pos = None;
            for (pos, node) in wires.children.iter().enumerate() {
                if let XmlNode::Element(w) = node
                    && w.name == "wire"
                {
                    if seen == keep {
                        keep_pos = Some(pos);
                    }
                    if seen == remove {
                        remove_pos = Some(pos);
                    }
                    seen += 1;
                }
            }
            if let Some(pos) = keep_pos
                && let XmlNode::Element(w) = &mut wires.children[pos]
            {
                let p1_el = ensure_child(w, "p1");
                set_attr(p1_el, "x", p1.0.to_string());
                set_attr(p1_el, "y", p1.1.to_string());
                let p2_el = ensure_child(w, "p2");
                set_attr(p2_el, "x", p2.0.to_string());
                set_attr(p2_el, "y", p2.1.to_string());
            }
            if let Some(pos) = remove_pos {
                wires.children.remove(pos);
            }
        }
        self.finish_edit();
        Some(keep)
    }

    /// Copies all attributes from element `src` onto element `dst`, preserving
    /// `dst`'s position, `Label` and `rotation` (Java pipette semantics).
    pub fn copy_element_attributes(&mut self, src: usize, dst: usize) -> Result<(), String> {
        self.ensure_unlocked()?;
        let count = self.element_count();
        if src >= count {
            return Err(format!("element index {src} out of bounds"));
        }
        if dst >= count {
            return Err(format!("element index {dst} out of bounds"));
        }
        if src == dst {
            return Ok(());
        }
        let src_node = self
            .element_node(src)
            .cloned()
            .ok_or_else(|| format!("element index {src} out of bounds"))?;
        let dst_node = self
            .element_node(dst)
            .cloned()
            .ok_or_else(|| format!("element index {dst} out of bounds"))?;
        let attrs = merged_attributes(&src_node, &dst_node);
        self.begin_edit();
        let dst_mut = self.element_node_mut(dst).expect("validated element index");
        replace_attrs_block(dst_mut, attrs);
        self.finish_edit();
        Ok(())
    }

    /// Replaces element `dst`'s type and attributes with those of `src`,
    /// keeping `dst`'s position, `Label` and `rotation` (Java pipette
    /// semantics).
    pub fn replace_element_type(&mut self, dst: usize, src: usize) -> Result<(), String> {
        self.ensure_unlocked()?;
        let count = self.element_count();
        if src >= count {
            return Err(format!("element index {src} out of bounds"));
        }
        if dst >= count {
            return Err(format!("element index {dst} out of bounds"));
        }
        if src == dst {
            return Ok(());
        }
        let src_node = self
            .element_node(src)
            .cloned()
            .ok_or_else(|| format!("element index {src} out of bounds"))?;
        let dst_node = self
            .element_node(dst)
            .cloned()
            .ok_or_else(|| format!("element index {dst} out of bounds"))?;
        let attrs = merged_attributes(&src_node, &dst_node);
        let element_name = self.circuit.elements[src].element_name.clone();
        self.begin_edit();
        let dst_mut = self.element_node_mut(dst).expect("validated element index");
        set_element_name(dst_mut, &element_name);
        replace_attrs_block(dst_mut, attrs);
        self.finish_edit();
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Restores the XML snapshot from before the last edit. Byte-identical to
    /// the previous `to_xml()` output. Locked circuits reject undo/redo.
    pub fn undo(&mut self) -> bool {
        if self.is_locked() {
            return false;
        }
        let Some(snap) = self.undo_stack.pop() else {
            return false;
        };
        let current = Snapshot {
            root: std::mem::replace(&mut self.file.root, snap.root),
            dirty: self.dirty,
        };
        self.redo_stack.push(current);
        self.dirty = snap.dirty;
        self.refresh_cache();
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.is_locked() {
            return false;
        }
        let Some(snap) = self.redo_stack.pop() else {
            return false;
        };
        let current = Snapshot {
            root: std::mem::replace(&mut self.file.root, snap.root),
            dirty: self.dirty,
        };
        self.undo_stack.push(current);
        self.dirty = snap.dirty;
        self.refresh_cache();
        true
    }

    /// Copies the selected elements plus wires whose both endpoints (`p1` and
    /// `p2`) coincide with positions of selected elements or with one of their
    /// pin coordinates (internal wires).
    pub fn copy_selection(&self, element_indices: &[usize]) -> ClipboardFragment {
        let unique = self
            .checked_unique_element_indices(element_indices)
            .unwrap_or_default();
        let mut positions: Vec<(i64, i64)> = unique
            .iter()
            .map(|&i| self.circuit.elements[i].pos)
            .collect();
        for &i in &unique {
            if let Ok(pins) = digital_components::pins::element_pins(&self.circuit.elements[i]) {
                for p in pins {
                    positions.push(p.pos);
                }
            }
        }
        let elements: Vec<DigElement> = unique
            .iter()
            .map(|&i| self.circuit.elements[i].clone())
            .collect();
        let mut wires = Vec::new();
        if !positions.is_empty() {
            for w in &self.circuit.wires {
                if positions.contains(&w.p1) && positions.contains(&w.p2) {
                    wires.push(*w);
                }
            }
        }
        ClipboardFragment { elements, wires }
    }

    /// Pastes a clipboard fragment translated by exactly `offset` (no hidden
    /// accumulation across consecutive pastes; callers wanting cascade offsets
    /// pass increasing offsets). Internal wires of the fragment are pasted with
    /// the same offset applied to both endpoints (even at `offset = (0,0)`).
    /// Returns the indices of the newly added elements.
    pub fn paste(&mut self, fragment: &ClipboardFragment, offset: (i64, i64)) -> Vec<usize> {
        if self.is_locked() || (fragment.elements.is_empty() && fragment.wires.is_empty()) {
            return Vec::new();
        }
        self.begin_edit();
        let base = self.element_count();
        let mut new_indices = Vec::with_capacity(fragment.elements.len());
        for (n, el) in fragment.elements.iter().enumerate() {
            let mut ve = XmlElement::new("visualElement");
            ve.children
                .push(XmlNode::Element(text_el("elementName", &el.element_name)));
            let mut ea = XmlElement::new("elementAttributes");
            for (k, v) in el.attributes.iter() {
                upsert_entry(&mut ea, k, v);
            }
            ve.children.push(XmlNode::Element(ea));
            let mut pos_el = XmlElement::new("pos");
            set_attr(&mut pos_el, "x", (el.pos.0 + offset.0).to_string());
            set_attr(&mut pos_el, "y", (el.pos.1 + offset.1).to_string());
            ve.children.push(XmlNode::Element(pos_el));
            self.ensure_visual_elements()
                .children
                .push(XmlNode::Element(ve));
            new_indices.push(base + n);
        }
        if !fragment.wires.is_empty() {
            let wires = self.ensure_wires_container();
            for w in &fragment.wires {
                let np1 = (w.p1.0 + offset.0, w.p1.1 + offset.1);
                let np2 = (w.p2.0 + offset.0, w.p2.1 + offset.1);
                wires
                    .children
                    .push(XmlNode::Element(make_wire_xml(np1, np2)));
            }
        }
        self.finish_edit();
        new_indices
    }

    /// Copies and immediately pastes the given elements with
    /// [`DUPLICATE_OFFSET`] (`(40, 40)`), including internal wires, as a single
    /// undoable step. Returns the new element indices.
    pub fn duplicate(&mut self, indices: &[usize]) -> Vec<usize> {
        if self.is_locked() {
            return Vec::new();
        }
        let fragment = self.copy_selection(indices);
        self.paste(&fragment, DUPLICATE_OFFSET)
    }

    /// Pastes a clipboard fragment like [`Self::paste`] but renames labels that
    /// collide with labels already present in the circuit (Java
    /// `CopiedElementLabelRenamer`, `SETTINGS_RENAME_LABELS`).
    pub fn paste_renaming_labels(
        &mut self,
        fragment: &ClipboardFragment,
        offset: (i64, i64),
    ) -> Vec<usize> {
        if self.is_locked() || (fragment.elements.is_empty() && fragment.wires.is_empty()) {
            return Vec::new();
        }
        let mut renamed = fragment.clone();
        rename_copied_labels(&mut renamed.elements, &self.circuit.elements);
        self.paste(&renamed, offset)
    }

    /// Renames every tunnel with `NetName == old` to `new`. When
    /// `rename_labels` is true, elements whose `Label == old` are renamed as
    /// well (`SETTINGS_RENAME_LABELS` linkage). Returns the number of changed
    /// elements.
    pub fn rename_tunnel_with_labels(
        &mut self,
        old: &str,
        new: &str,
        rename_labels: bool,
    ) -> Result<usize, String> {
        self.ensure_unlocked()?;
        if old.is_empty() || old == new {
            return Ok(0);
        }
        let tunnels: Vec<usize> = self
            .circuit
            .elements
            .iter()
            .enumerate()
            .filter(|(_, el)| el.element_name == "Tunnel" && el.attributes.string("NetName") == old)
            .map(|(i, _)| i)
            .collect();
        let labels: Vec<usize> = if rename_labels {
            self.circuit
                .elements
                .iter()
                .enumerate()
                .filter(|(_, el)| {
                    el.element_name != "Tunnel" && el.attributes.string("Label") == old
                })
                .map(|(i, _)| i)
                .collect()
        } else {
            Vec::new()
        };
        let mut changed = 0usize;
        for &i in &tunnels {
            self.set_element_attribute_raw(i, "NetName", AttrValue::Text(new.to_string()))?;
            changed += 1;
        }
        for &i in &labels {
            self.set_element_attribute_raw(i, "Label", AttrValue::Text(new.to_string()))?;
            changed += 1;
        }
        Ok(changed)
    }

    /// Tunnel names that appear exactly once in the circuit (unpaired tunnels).
    pub fn unpaired_tunnels(&self) -> Vec<String> {
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for el in &self.circuit.elements {
            if el.element_name == "Tunnel" {
                let name = el.attributes.string("NetName");
                if !name.is_empty() {
                    *counts.entry(name).or_insert(0) += 1;
                }
            }
        }
        counts
            .into_iter()
            .filter(|(_, n)| *n == 1)
            .map(|(name, _)| name)
            .collect()
    }

    /// Source `.dig` path of a custom-circuit element (Java
    /// `attr_openCircuitLabel`). Relative paths resolve against the document's
    /// directory.
    pub fn subcircuit_source_path(&self, index: usize) -> Option<PathBuf> {
        let el = self.circuit.elements.get(index)?;
        if !el.element_name.ends_with(".dig") {
            return None;
        }
        let path = PathBuf::from(&el.element_name);
        if path.is_absolute() {
            return Some(path);
        }
        let base = self.path.as_ref().and_then(|p| p.parent())?;
        Some(base.join(path))
    }

    /// Moves element `index` by `(dx, dy)`; when the destination is occupied by
    /// another element of the same type, the two elements swap positions
    /// instead (Java `OrderMerger` / `ModifyMoveSelected`). Returns `true` when
    /// a swap happened.
    pub fn swap_elements_on_overlap(
        &mut self,
        index: usize,
        dx: i64,
        dy: i64,
    ) -> Result<bool, String> {
        self.ensure_unlocked()?;
        let count = self.element_count();
        if index >= count {
            return Err(format!("element index {index} out of bounds"));
        }
        let src = &self.circuit.elements[index];
        let target = (src.pos.0 + dx, src.pos.1 + dy);
        let name = src.element_name.clone();
        let other = self
            .circuit
            .elements
            .iter()
            .enumerate()
            .find_map(|(i, el)| {
                (i != index && el.element_name == name && el.pos == target).then_some(i)
            });
        let Some(other) = other else {
            return Ok(false);
        };
        let a_pos = self.circuit.elements[index].pos;
        let b_pos = self.circuit.elements[other].pos;
        self.begin_edit();
        for (i, pos) in [(index, b_pos), (other, a_pos)] {
            if let Some(ve) = self.element_node_mut(i) {
                let pos_el = ensure_child(ve, "pos");
                set_attr(pos_el, "x", pos.0.to_string());
                set_attr(pos_el, "y", pos.1.to_string());
            }
        }
        self.finish_edit();
        Ok(true)
    }

    /// Inserts wires between a freshly placed element `index` and compatible
    /// pins of neighbouring elements (Java `CircuitComponent.insertWires` /
    /// `insertWirePin`). For every pin the grid cell one step in the pin's
    /// outward direction is probed; when exactly one other element has a pin
    /// there with the opposite direction (`input` ↔ `output`), a wire is
    /// added unless an identical wire already exists. Returns the number of
    /// wires inserted.
    pub fn auto_wire_placed_element(&mut self, index: usize) -> Result<usize, String> {
        self.ensure_unlocked()?;
        let count = self.element_count();
        if index >= count {
            return Err(format!("element index {index} out of bounds"));
        }
        const STEP: i64 = 20;
        let placed = self.circuit.elements[index].clone();
        let rot = placed.attributes.rotation();
        let pins = element_pins(&placed).map_err(|e| e.to_string())?;
        let mut others: Vec<Vec<digital_components::pins::ElemPin>> = Vec::new();
        for (i, el) in self.circuit.elements.iter().enumerate() {
            if i == index {
                continue;
            }
            if let Ok(p) = element_pins(el) {
                others.push(p);
            }
        }
        let mut to_add: Vec<((i64, i64), (i64, i64))> = Vec::new();
        for p in &pins {
            let off = if p.dir == PinDir::Input {
                (-STEP, 0)
            } else {
                (STEP, 0)
            };
            let (ox, oy) = match rot.rem_euclid(4) {
                0 => (off.0, off.1),
                1 => (off.1, -off.0),
                2 => (-off.0, -off.1),
                _ => (-off.1, off.0),
            };
            let target = (p.pos.0 + ox, p.pos.1 + oy);
            let mut found: Option<((i64, i64), PinDir)> = None;
            let mut abort = false;
            for opins in &others {
                if let Some(op) = opins.iter().find(|op| op.pos == target) {
                    if found.is_some() {
                        abort = true;
                        break;
                    }
                    found = Some((op.pos, op.dir));
                }
                if opins.iter().any(|op| op.pos == p.pos) {
                    abort = true;
                    break;
                }
            }
            if abort {
                continue;
            }
            let Some((fpos, fdir)) = found else {
                continue;
            };
            let compatible = matches!(
                (p.dir, fdir),
                (PinDir::Input, PinDir::Output) | (PinDir::Output, PinDir::Input)
            );
            if !compatible {
                continue;
            }
            let a = fpos;
            let b = p.pos;
            let exists = self
                .circuit
                .wires
                .iter()
                .any(|w| (w.p1 == a && w.p2 == b) || (w.p1 == b && w.p2 == a));
            let queued = to_add
                .iter()
                .any(|&(x, y)| (x == a && y == b) || (x == b && y == a));
            if !exists && !queued {
                to_add.push((a, b));
            }
        }
        let mut added = 0;
        for (a, b) in to_add {
            if self.add_wire(a, b).is_some() {
                added += 1;
            }
        }
        Ok(added)
    }

    // -----------------------------------------------------------------------
    // Internals
    // -----------------------------------------------------------------------

    fn element_count(&self) -> usize {
        self.circuit.elements.len()
    }

    fn ensure_unlocked(&self) -> Result<(), String> {
        if self.is_locked() {
            Err(LOCKED_ERROR.to_string())
        } else {
            Ok(())
        }
    }

    fn checked_unique_element_indices(&self, indices: &[usize]) -> Result<Vec<usize>, String> {
        let len = self.element_count();
        let mut out: Vec<usize> = Vec::new();
        for &i in indices {
            if i >= len {
                return Err(format!("element index {i} out of bounds (len {len})"));
            }
            if !out.contains(&i) {
                out.push(i);
            }
        }
        Ok(out)
    }

    fn begin_edit(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(Snapshot {
            root: self.file.root.clone(),
            dirty: self.dirty,
        });
        self.redo_stack.clear();
    }

    fn finish_edit(&mut self) {
        self.dirty = true;
        self.refresh_cache();
    }

    fn refresh_origin(&mut self) {
        self.file.origin = self.path.clone();
        self.circuit.origin = self.path.clone();
    }

    fn refresh_cache(&mut self) {
        self.circuit = self.file.circuit();
        self.refresh_origin();
    }

    fn remove_element_attribute_entry(&mut self, index: usize, key: &str) -> Result<(), String> {
        if index >= self.element_count() {
            return Err(format!("element index {index} out of bounds"));
        }
        self.begin_edit();
        if let Some(ve) = self.element_node_mut(index) {
            for node in &mut ve.children {
                if let XmlNode::Element(ea) = node
                    && ea.name == "elementAttributes"
                {
                    ea.children.retain(|c| {
                        !(matches!(c, XmlNode::Element(e)
                            if e.name == "entry" && entry_key(e).as_deref() == Some(key)))
                    });
                }
            }
        }
        self.finish_edit();
        Ok(())
    }

    fn visual_elements_mut_opt(&mut self) -> Option<&mut XmlElement> {
        self.file.root.children.iter_mut().find_map(|n| match n {
            XmlNode::Element(e) if e.name == "visualElements" => Some(e),
            _ => None,
        })
    }

    fn ensure_visual_elements(&mut self) -> &mut XmlElement {
        if self.visual_elements_mut_opt().is_none() {
            let pos = self
                .file
                .root
                .children
                .iter()
                .position(|n| matches!(n, XmlNode::Element(e) if e.name == "wires"));
            let node = XmlNode::Element(XmlElement::new("visualElements"));
            match pos {
                Some(i) => self.file.root.children.insert(i, node),
                None => self.file.root.children.push(node),
            }
        }
        self.visual_elements_mut_opt()
            .expect("visualElements exists")
    }

    fn wires_container_mut_opt(&mut self) -> Option<&mut XmlElement> {
        self.file.root.children.iter_mut().find_map(|n| match n {
            XmlNode::Element(e) if e.name == "wires" => Some(e),
            _ => None,
        })
    }

    fn ensure_wires_container(&mut self) -> &mut XmlElement {
        if self.wires_container_mut_opt().is_none() {
            self.file
                .root
                .children
                .push(XmlNode::Element(XmlElement::new("wires")));
        }
        self.wires_container_mut_opt().expect("wires exists")
    }

    fn element_node(&self, index: usize) -> Option<&XmlElement> {
        let vis = self.file.root.children.iter().find_map(|n| match n {
            XmlNode::Element(e) if e.name == "visualElements" => Some(e),
            _ => None,
        })?;
        vis.children
            .iter()
            .filter_map(|n| match n {
                XmlNode::Element(e) if e.name == "visualElement" => Some(e),
                _ => None,
            })
            .nth(index)
    }

    fn element_node_mut(&mut self, index: usize) -> Option<&mut XmlElement> {
        let vis = self.file.root.children.iter_mut().find_map(|n| match n {
            XmlNode::Element(e) if e.name == "visualElements" => Some(e),
            _ => None,
        })?;
        vis.children
            .iter_mut()
            .filter_map(|n| match n {
                XmlNode::Element(e) if e.name == "visualElement" => Some(e),
                _ => None,
            })
            .nth(index)
    }
}

// ---------------------------------------------------------------------------
// XML helpers
// ---------------------------------------------------------------------------

fn text_el(name: &str, text: &str) -> XmlElement {
    let mut e = XmlElement::new(name);
    if !text.is_empty() {
        e.children.push(XmlNode::Text(text.to_string()));
    }
    e
}

type WireUpdate = (usize, (i64, i64), (i64, i64));

fn set_attr(el: &mut XmlElement, name: &str, value: String) {
    if let Some(pair) = el.attrs.iter_mut().find(|(k, _)| k == name) {
        pair.1 = value;
    } else {
        el.attrs.push((name.to_string(), value));
    }
}

fn ensure_child<'a>(parent: &'a mut XmlElement, name: &str) -> &'a mut XmlElement {
    let pos = parent
        .children
        .iter()
        .position(|n| matches!(n, XmlNode::Element(e) if e.name == name));
    let idx = match pos {
        Some(i) => i,
        None => {
            let insert_at = if name == "pos" {
                parent.children.len()
            } else {
                parent
                    .children
                    .iter()
                    .position(|n| matches!(n, XmlNode::Element(e) if e.name == "pos"))
                    .unwrap_or(parent.children.len())
            };
            parent
                .children
                .insert(insert_at, XmlNode::Element(XmlElement::new(name)));
            insert_at
        }
    };
    match &mut parent.children[idx] {
        XmlNode::Element(e) => e,
        XmlNode::Text(_) => unreachable!(),
    }
}

fn ensure_attrs_block(ve: &mut XmlElement) -> &mut XmlElement {
    ensure_child(ve, "elementAttributes")
}

fn circuit_attrs_mut_opt(root: &mut XmlElement) -> Option<&mut XmlElement> {
    root.children.iter_mut().find_map(|n| match n {
        XmlNode::Element(e) if e.name == "attributes" => Some(e),
        _ => None,
    })
}

fn ensure_circuit_attrs_block(root: &mut XmlElement) -> &mut XmlElement {
    if circuit_attrs_mut_opt(root).is_none() {
        let insert_at = root
            .children
            .iter()
            .position(|n| matches!(n, XmlNode::Element(e) if e.name == "version"))
            .map(|i| i + 1)
            .unwrap_or(0);
        root.children
            .insert(insert_at, XmlNode::Element(XmlElement::new("attributes")));
    }
    circuit_attrs_mut_opt(root).expect("attributes exists")
}

fn entry_key(entry: &XmlElement) -> Option<String> {
    entry
        .element_children()
        .next()
        .map(|k| k.deep_text().trim().to_string())
}

fn upsert_entry(block: &mut XmlElement, key: &str, value: &AttrValue) {
    for node in &mut block.children {
        if let XmlNode::Element(entry) = node
            && entry.name == "entry"
            && entry_key(entry).as_deref() == Some(key)
        {
            let value_pos = entry
                .children
                .iter()
                .enumerate()
                .filter(|(_, n)| matches!(n, XmlNode::Element(_)))
                .nth(1)
                .map(|(i, _)| i);
            let existing = value_pos.and_then(|i| match &entry.children[i] {
                XmlNode::Element(e) => Some(e),
                XmlNode::Text(_) => None,
            });
            let new_val = attr_value_to_xml(key, value, existing);
            match value_pos {
                Some(i) => entry.children[i] = XmlNode::Element(new_val),
                None => entry.children.push(XmlNode::Element(new_val)),
            }
            return;
        }
    }
    let mut entry = XmlElement::new("entry");
    entry
        .children
        .push(XmlNode::Element(text_el("string", key)));
    entry
        .children
        .push(XmlNode::Element(attr_value_to_xml(key, value, None)));
    block.children.push(XmlNode::Element(entry));
}

/// Picks the XStream tag for a new scalar `<entry>` so Digital (Java XStream)
/// reads the value with the right Java type (`int`/`long`/`boolean`/`string`).
fn new_value_tag(key: &str, text: &str) -> &'static str {
    use digital_components::keys::KeyKind;
    if let Some(info) = digital_components::keys::key_info(key) {
        return match info.kind {
            KeyKind::Int => "int",
            KeyKind::Color => "awt-color",
            KeyKind::Long => "long",
            KeyKind::Bool => "boolean",
            KeyKind::Str => "string",
            _ => fallback_tag(key, text),
        };
    }
    fallback_tag(key, text)
}

fn fallback_tag(key: &str, text: &str) -> &'static str {
    let t = text.trim();
    if (t == "true" || t == "false")
        && matches!(
            key,
            "mirror"
                | "wideShape"
                | "invertOutput"
                | "isHighZ"
                | "enabled"
                | "flipSelPos"
                | "valueIsProbe"
                | "isProgramMemory"
                | "unidirectional"
                | "withEnable"
                | "runRealTime"
                | "microStep"
                | "snapToGrid"
                | "lockedMode"
                | "Closed"
        )
    {
        return "boolean";
    }
    if key == "Value" {
        return "long";
    }
    if t.parse::<i64>().is_ok()
        && !matches!(key, "Label" | "NetName" | "Description" | "Testdata")
        && (matches!(
            key,
            "Inputs"
                | "Bits"
                | "Width"
                | "Size"
                | "Default"
                | "Frequency"
                | "Selector Bits"
                | "AddrBits"
                | "Addr Bits"
                | "inputBits"
                | "outputBits"
                | "graphicWidth"
                | "graphicHeight"
                | "RectWidth"
                | "RectHeight"
                | "textFontSize"
                | "maxStepCount"
                | "midiChannel"
                | "port"
                | "splitterSpreading"
        ) || key.ends_with("Bits"))
    {
        return "int";
    }
    "string"
}

fn attr_value_to_xml(key: &str, value: &AttrValue, existing: Option<&XmlElement>) -> XmlElement {
    match value {
        AttrValue::Text(s) => {
            let tag = if let Some(ex) = existing {
                if key == "rotation" && ex.name == "rotation" {
                    let mut e = XmlElement::new("rotation");
                    e.attrs.push(("rotation".to_string(), s.clone()));
                    return e;
                }
                ex.name.clone()
            } else if key == "rotation" {
                let mut e = XmlElement::new("rotation");
                e.attrs.push(("rotation".to_string(), s.clone()));
                return e;
            } else {
                new_value_tag(key, s).to_string()
            };
            text_el(&tag, s)
        }
        AttrValue::Tagged {
            tag,
            attrs,
            children,
            text,
        } => {
            let mut e = XmlElement {
                name: tag.clone(),
                attrs: attrs.clone(),
                children: Vec::new(),
            };
            for c in children {
                e.children
                    .push(XmlNode::Element(attr_value_to_xml(key, c, None)));
            }
            if !text.is_empty() {
                e.children.push(XmlNode::Text(text.clone()));
            }
            e
        }
    }
}

fn make_wire_xml(p1: (i64, i64), p2: (i64, i64)) -> XmlElement {
    let mut w = XmlElement::new("wire");
    let mut a = XmlElement::new("p1");
    set_attr(&mut a, "x", p1.0.to_string());
    set_attr(&mut a, "y", p1.1.to_string());
    let mut b = XmlElement::new("p2");
    set_attr(&mut b, "x", p2.0.to_string());
    set_attr(&mut b, "y", p2.1.to_string());
    w.children.push(XmlNode::Element(a));
    w.children.push(XmlNode::Element(b));
    w
}

/// Merges two collinear wire segments that touch or overlap.
///
/// Returns the merged endpoints `(p1, p2)` when both segments lie on the same
/// horizontal, vertical or diagonal line and their extents overlap or touch.
/// Disjoint, non-collinear or zero-length inputs return `None`.
pub fn merge_wire_segments(
    a: ((i64, i64), (i64, i64)),
    b: ((i64, i64), (i64, i64)),
) -> Option<((i64, i64), (i64, i64))> {
    let (a1, a2) = a;
    let (b1, b2) = b;
    if a1 == a2 || b1 == b2 {
        return None;
    }
    if a1.1 == a2.1 && b1.1 == b2.1 && a1.1 == b1.1 {
        let (a_min, a_max) = (a1.0.min(a2.0), a1.0.max(a2.0));
        let (b_min, b_max) = (b1.0.min(b2.0), b1.0.max(b2.0));
        if a_max < b_min || b_max < a_min {
            return None;
        }
        let y = a1.1;
        let (x1, x2) = (a_min.min(b_min), a_max.max(b_max));
        return (x1 != x2).then_some(((x1, y), (x2, y)));
    }
    if a1.0 == a2.0 && b1.0 == b2.0 && a1.0 == b1.0 {
        let (a_min, a_max) = (a1.1.min(a2.1), a1.1.max(a2.1));
        let (b_min, b_max) = (b1.1.min(b2.1), b1.1.max(b2.1));
        if a_max < b_min || b_max < a_min {
            return None;
        }
        let x = a1.0;
        let (y1, y2) = (a_min.min(b_min), a_max.max(b_max));
        return (y1 != y2).then_some(((x, y1), (x, y2)));
    }
    let adx = (a2.0 - a1.0) as i128;
    let ady = (a2.1 - a1.1) as i128;
    let bdx = (b2.0 - b1.0) as i128;
    let bdy = (b2.1 - b1.1) as i128;
    if adx == 0 || ady == 0 || bdx == 0 || bdy == 0 {
        return None;
    }
    if adx * bdy != ady * bdx {
        return None;
    }
    let b1dx = (b1.0 - a1.0) as i128;
    let b1dy = (b1.1 - a1.1) as i128;
    if adx * b1dy != ady * b1dx {
        return None;
    }
    let b2dx = (b2.0 - a1.0) as i128;
    let b2dy = (b2.1 - a1.1) as i128;
    if adx * b2dy != ady * b2dx {
        return None;
    }
    let use_x = adx.abs() >= ady.abs();
    let key = |p: (i64, i64)| if use_x { p.0 } else { p.1 };
    let (a_min, a_max) = (key(a1).min(key(a2)), key(a1).max(key(a2)));
    let (b_min, b_max) = (key(b1).min(key(b2)), key(b1).max(key(b2)));
    if a_max < b_min || b_max < a_min {
        return None;
    }
    let mut pts = [a1, a2, b1, b2];
    pts.sort_by_key(|p| key(*p));
    let (p1, p2) = (pts[0], pts[3]);
    (p1 != p2).then_some((p1, p2))
}

fn element_attrs_block(node: &XmlElement) -> Option<&XmlElement> {
    node.children.iter().find_map(|n| match n {
        XmlNode::Element(e) if e.name == "elementAttributes" => Some(e),
        _ => None,
    })
}

fn preserved_attr_entries(dst: &XmlElement) -> Vec<XmlElement> {
    let Some(attrs) = element_attrs_block(dst) else {
        return Vec::new();
    };
    attrs
        .children
        .iter()
        .filter_map(|n| match n {
            XmlNode::Element(entry)
                if entry.name == "entry"
                    && matches!(entry_key(entry).as_deref(), Some("Label" | "rotation")) =>
            {
                Some(entry.clone())
            }
            _ => None,
        })
        .collect()
}

fn merged_attributes(src: &XmlElement, dst: &XmlElement) -> Vec<XmlNode> {
    let mut out: Vec<XmlNode> = Vec::new();
    if let Some(attrs) = element_attrs_block(src) {
        for node in &attrs.children {
            if let XmlNode::Element(entry) = node
                && entry.name == "entry"
                && matches!(entry_key(entry).as_deref(), Some("Label" | "rotation"))
            {
                continue;
            }
            out.push(node.clone());
        }
    }
    for entry in preserved_attr_entries(dst) {
        out.push(XmlNode::Element(entry));
    }
    out
}

fn replace_attrs_block(node: &mut XmlElement, children: Vec<XmlNode>) {
    let block = ensure_child(node, "elementAttributes");
    block.children = children;
}

fn set_element_name(node: &mut XmlElement, name: &str) {
    if let Some(pos) = node
        .children
        .iter()
        .position(|n| matches!(n, XmlNode::Element(e) if e.name == "elementName"))
    {
        if let XmlNode::Element(el) = &mut node.children[pos] {
            el.children.clear();
            if !name.is_empty() {
                el.children.push(XmlNode::Text(name.to_string()));
            }
        }
    } else {
        node.children
            .insert(0, XmlNode::Element(text_el("elementName", name)));
    }
}

fn temp_sibling_path(target: &Path) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut name = target
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    name.push(format!(".tmp.{}-{seq}-{stamp}", std::process::id()));
    match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join(&name),
        _ => PathBuf::from(&name),
    }
}

#[cfg(test)]
struct TempDirGuard(PathBuf);

#[cfg(test)]
impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "digital-rs-doc-{tag}-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

#[cfg(test)]
impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_core::attrs::Attrs;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit customRootAttr="keepme">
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
        <entry><string>Label</string><string>G1</string></entry>
        <entry><string>Bits</string><int>4</int></entry>
        <entry><string>unknownAttr</string><unknownType a="b"><inner>xyz</inner></unknownType></entry>
      </elementAttributes>
      <pos x="600" y="240"/>
    </visualElement>
    <visualElement>
      <elementName>Not</elementName>
      <elementAttributes>
        <entry><string>rotation</string><rotation rotation="3"/></entry>
      </elementAttributes>
      <pos x="800" y="240"/>
    </visualElement>
  </visualElements>
  <wires>
    <wire><p1 x="600" y="240"/><p2 x="800" y="240"/></wire>
    <wire><p1 x="800" y="240"/><p2 x="900" y="240"/></wire>
  </wires>
  <customExtension foo="bar"><payload>preserve &amp; me</payload></customExtension>
</circuit>"#;

    fn external_sample_path() -> Option<PathBuf> {
        let p = PathBuf::from(
            "D:/digital-ref/Digital-v0.31/Digital/examples/combinatorial/FullAdder.dig",
        );
        if p.exists() { Some(p) } else { None }
    }

    #[test]
    fn lossless_roundtrip_preserves_unknown_xml_and_circuit() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        assert!(!doc.dirty);
        assert_eq!(doc.circuit().elements.len(), 2);
        assert_eq!(doc.circuit().wires.len(), 2);
        assert_eq!(doc.circuit().attributes.string("shapeType"), "CUSTOM");
        assert!(doc.file.root.attr("customRootAttr").is_some());
        assert!(doc.file.root.child("customExtension").is_some());

        let dir = TempDirGuard::new("rt");
        let p = dir.0.join("round.dig");
        doc.save_as(&p).unwrap();
        assert!(!doc.dirty);
        assert_eq!(doc.path.as_deref(), Some(p.as_path()));

        let reopened = SchematicDocument::open(&p).unwrap();
        assert_eq!(reopened.to_xml(), doc.to_xml());
        assert_eq!(reopened.circuit().elements, doc.circuit().elements);
        assert_eq!(reopened.circuit().wires, doc.circuit().wires);
        assert_eq!(
            reopened.circuit().elements[0].attributes.get("unknownAttr"),
            doc.circuit().elements[0].attributes.get("unknownAttr")
        );
        assert!(reopened.file.root.child("customExtension").is_some());
    }

    #[test]
    fn external_full_adder_roundtrips_and_edits() {
        let Some(p) = external_sample_path() else {
            eprintln!("skipping external corpus: not found");
            return;
        };
        let mut doc = SchematicDocument::open(&p).unwrap();
        let orig = doc.to_xml();
        assert!(doc.circuit().elements.len() > 5);
        doc.move_elements(&[0, 1], 20, -20).unwrap();
        assert_ne!(doc.to_xml(), orig);
        assert!(doc.undo());
        assert_eq!(doc.to_xml(), orig);
        assert!(!doc.dirty);
    }

    #[test]
    fn copy_selection_includes_pin_connected_wires() {
        let Some(p) = external_sample_path() else {
            eprintln!("skipping external corpus: not found");
            return;
        };
        let doc = SchematicDocument::open(&p).unwrap();
        let all: Vec<usize> = (0..doc.circuit().elements.len()).collect();
        let frag = doc.copy_selection(&all);
        assert_eq!(frag.elements.len(), doc.circuit().elements.len());
        assert!(
            !frag.wires.is_empty(),
            "wires connected to element pins must be copied"
        );
        let xml = frag.to_xml();
        let back = ClipboardFragment::from_xml(&xml).unwrap();
        assert_eq!(back.elements.len(), frag.elements.len());
        assert_eq!(back.wires.len(), frag.wires.len());
    }

    #[test]
    fn new_empty_is_valid_and_editable() {
        let mut doc = SchematicDocument::new_empty();
        assert_eq!(doc.circuit().version, "1");
        assert_eq!(doc.circuit().elements.len(), 0);
        assert_eq!(doc.circuit().wires.len(), 0);
        let i = doc.add_element("And", (100, 200), &[]);
        assert_eq!(i, 0);
        assert_eq!(doc.circuit().elements[0].pos, (100, 200));
        assert_eq!(doc.circuit().elements[0].attributes.rotation(), 0);
        assert_eq!(doc.circuit().elements[0].attributes.label(), "");
        let w = doc.add_wire((100, 200), (120, 200));
        assert_eq!(w, Some(0));
        assert!(SchematicDocument::from_xml(&doc.to_xml()).is_ok());
        assert!(doc.save().is_err(), "save without path must fail clearly");
    }

    #[test]
    fn move_elements_updates_positions_and_handles_duplicate_indices() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        doc.move_elements(&[0, 0], 10, -5).unwrap();
        assert_eq!(doc.circuit().elements[0].pos, (610, 235));
        assert_eq!(doc.circuit().elements[1].pos, (800, 240));
        assert!(doc.dirty);
    }

    #[test]
    fn label_and_generic_attribute_updates_keep_xstream_format() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        doc.set_element_label(0, "Sum & Carry").unwrap();
        assert_eq!(doc.circuit().elements[0].attributes.label(), "Sum & Carry");
        let xml = doc.to_xml();
        assert!(xml.contains("<string>Sum &amp; Carry</string>"));

        // Updating existing int entry keeps <int> tag.
        doc.set_element_attribute(0, "Bits", AttrValue::Text("8".into()))
            .unwrap();
        assert_eq!(doc.circuit().elements[0].attributes.bits(), 8);
        assert!(doc.to_xml().contains("<int>8</int>"));

        // New attribute insertion.
        doc.set_element_attribute(0, "mirror", AttrValue::Text("true".into()))
            .unwrap();
        assert!(doc.circuit().elements[0].attributes.mirror());

        // Rotation update on element that had no rotation entry.
        doc.set_element_attribute(0, "rotation", AttrValue::Text("2".into()))
            .unwrap();
        assert_eq!(doc.circuit().elements[0].attributes.rotation(), 2);

        // Empty label removes entry, circuit() still reads "".
        doc.set_element_label(0, "").unwrap();
        assert_eq!(doc.circuit().elements[0].attributes.label(), "");
        assert!(doc.circuit().elements[0].attributes.get("Label").is_none());
    }

    #[test]
    fn add_remove_elements_and_wires_indices_and_reparse() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        let idx = doc.add_element(
            "Or",
            (50, 60),
            &[("Label".to_string(), AttrValue::text("O1"))],
        );
        assert_eq!(idx, 2);
        assert_eq!(doc.circuit().elements.len(), 3);
        assert_eq!(doc.circuit().elements[2].attributes.label(), "O1");

        doc.remove_elements(&[0]).unwrap();
        assert_eq!(doc.circuit().elements.len(), 2);
        assert_eq!(doc.circuit().elements[0].element_name, "Not");
        assert_eq!(doc.circuit().elements[1].element_name, "Or");

        doc.remove_wires(&[1, 1]).unwrap();
        assert_eq!(doc.circuit().wires.len(), 1);
        assert_eq!(doc.circuit().wires[0].p1, (600, 240));

        let reparsed = DigFile::parse(&doc.to_xml(), None).unwrap();
        assert_eq!(reparsed.circuit().elements.len(), 2);
        assert_eq!(reparsed.circuit().wires.len(), 1);
    }

    #[test]
    fn add_wire_skips_zero_length_and_duplicates() {
        let mut doc = SchematicDocument::new_empty();
        assert_eq!(doc.add_wire((5, 5), (5, 5)), None);
        assert!(!doc.dirty);
        assert!(!doc.can_undo());
        assert_eq!(doc.add_wire((0, 0), (20, 0)), Some(0));
        assert_eq!(doc.add_wire((0, 0), (20, 0)), None);
        assert_eq!(doc.add_wire((20, 0), (0, 0)), None);
        assert_eq!(doc.circuit().wires.len(), 1);
        doc.update_wire_endpoints(0, (0, 0), (40, 0)).unwrap();
        assert_eq!(doc.circuit().wires[0].p2, (40, 0));
    }

    #[test]
    fn undo_redo_multiple_steps_restores_exact_xml() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        let xml0 = doc.to_xml();
        doc.move_elements(&[0], 40, 0).unwrap();
        let xml1 = doc.to_xml();
        doc.set_element_label(1, "INV").unwrap();
        let xml2 = doc.to_xml();
        doc.remove_elements(&[0]).unwrap();
        let xml3 = doc.to_xml();

        assert!(doc.undo());
        assert_eq!(doc.to_xml(), xml2);
        assert!(doc.undo());
        assert_eq!(doc.to_xml(), xml1);
        assert!(doc.undo());
        assert_eq!(doc.to_xml(), xml0);
        assert!(!doc.dirty);
        assert!(!doc.undo());

        assert!(doc.redo());
        assert_eq!(doc.to_xml(), xml1);
        assert!(doc.redo());
        assert!(doc.redo());
        assert_eq!(doc.to_xml(), xml3);
        assert!(doc.dirty);
        assert!(!doc.redo());
    }

    #[test]
    fn new_edit_clears_redo_stack() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        doc.move_elements(&[0], 20, 0).unwrap();
        assert!(doc.undo());
        assert!(doc.can_redo());
        doc.move_elements(&[1], 20, 0).unwrap();
        assert!(!doc.can_redo());
        assert!(!doc.redo());
    }

    #[test]
    fn atomic_save_overwrites_existing_without_leftover_tmp() {
        let dir = TempDirGuard::new("atomic");
        let p = dir.0.join("save.dig");
        fs::write(&p, "old content that is much longer than new".repeat(100)).unwrap();
        let mut doc = SchematicDocument::new_empty();
        doc.save_as(&p).unwrap();
        assert!(!doc.dirty);
        assert!(!dir.0.join("save.dig.tmp").exists());
        let first = fs::read_to_string(&p).unwrap();
        assert_eq!(first, doc.to_xml());

        doc.add_element("XOr", (10, 20), &[]);
        assert!(doc.dirty);
        doc.save().unwrap();
        assert!(!doc.dirty);
        assert!(!dir.0.join("save.dig.tmp").exists());
        assert_ne!(fs::read_to_string(&p).unwrap(), first);
        let reopened = SchematicDocument::open(&p).unwrap();
        assert_eq!(reopened.circuit().elements.len(), 1);
    }

    #[test]
    fn clipboard_paste_offsets_elements_and_internal_wires() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        // Select elements 0 and 1: wire 0 connects (600,240)-(800,240), wire 1 has external end (900,240).
        let frag = doc.copy_selection(&[0, 1]);
        assert_eq!(frag.elements.len(), 2);
        assert_eq!(frag.wires.len(), 1);

        let new_idx = doc.paste(&frag, (100, 200));
        assert_eq!(new_idx, vec![2, 3]);
        assert_eq!(doc.circuit().elements[2].pos, (700, 440));
        assert_eq!(doc.circuit().elements[3].pos, (900, 440));
        assert_eq!(doc.circuit().wires.len(), 3);
        assert_eq!(doc.circuit().wires[2].p1, (700, 440));
        assert_eq!(doc.circuit().wires[2].p2, (900, 440));

        // Second paste with a different offset is caller-controlled, not cumulative.
        let second = doc.paste(&frag, (200, 0));
        assert_eq!(second, vec![4, 5]);
        assert_eq!(doc.circuit().elements[4].pos, (800, 240));
    }

    #[test]
    fn clipboard_filters_external_wires_and_duplicate_translates() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        let frag = doc.copy_selection(&[0]);
        assert_eq!(frag.elements.len(), 1);
        assert!(frag.wires.is_empty(), "external wires must not be copied");

        let dup = doc.duplicate(&[0, 1]);
        assert_eq!(dup, vec![2, 3]);
        assert_eq!(doc.circuit().elements[2].pos, (640, 280));
        assert_eq!(doc.circuit().elements[3].pos, (840, 280));
        assert_eq!(doc.circuit().wires.len(), 3);
        assert_eq!(doc.circuit().wires[2].p1, (640, 280));
        assert_eq!(doc.circuit().wires[2].p2, (840, 280));
        assert!(doc.undo());
        assert_eq!(doc.circuit().elements.len(), 2);
    }

    #[test]
    fn out_of_bounds_errors_do_not_pollute_state_or_dirty() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        let xml = doc.to_xml();
        assert!(doc.move_elements(&[0, 99], 10, 10).is_err());
        assert!(doc.set_element_label(99, "bad").is_err());
        assert!(
            doc.set_element_attribute(99, "Bits", AttrValue::text("2"))
                .is_err()
        );
        assert!(doc.remove_elements(&[99]).is_err());
        assert!(doc.remove_wires(&[0, 99]).is_err());
        assert!(doc.update_wire_endpoints(99, (0, 0), (1, 1)).is_err());
        assert_eq!(doc.to_xml(), xml);
        assert!(!doc.dirty);
        assert!(!doc.can_undo());
    }

    #[test]
    fn locked_mode_blocks_structural_edits_and_roundtrips() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        assert!(!doc.is_locked());
        doc.set_locked(true).unwrap();
        assert!(doc.is_locked());
        let xml = doc.to_xml();
        assert!(xml.contains("<string>lockedMode</string>"));
        assert!(xml.contains("<boolean>true</boolean>"));

        assert_eq!(
            doc.move_elements(&[0], 20, 0),
            Err(LOCKED_ERROR.to_string())
        );
        assert_eq!(doc.set_element_label(0, "X"), Err(LOCKED_ERROR.to_string()));
        assert_eq!(
            doc.set_element_attribute(0, "Bits", AttrValue::text("8")),
            Err(LOCKED_ERROR.to_string())
        );
        assert_eq!(doc.remove_elements(&[0]), Err(LOCKED_ERROR.to_string()));
        assert_eq!(doc.remove_wires(&[0]), Err(LOCKED_ERROR.to_string()));
        assert_eq!(
            doc.update_wire_endpoints(0, (0, 0), (20, 0)),
            Err(LOCKED_ERROR.to_string())
        );
        assert_eq!(doc.add_wire((0, 0), (20, 0)), None);
        assert_eq!(doc.add_element("Or", (0, 0), &[]), LOCKED_ELEMENT_INDEX);
        assert_eq!(
            doc.try_add_element("Or", (0, 0), &[]),
            Err(LOCKED_ERROR.to_string())
        );
        let frag = doc.copy_selection(&[0]);
        assert!(doc.paste(&frag, (20, 20)).is_empty());
        assert!(doc.duplicate(&[0]).is_empty());
        assert!(!doc.undo());
        assert!(!doc.redo());
        assert_eq!(doc.to_xml(), xml);
        assert_eq!(doc.circuit().elements.len(), 2);
        assert_eq!(doc.circuit().wires.len(), 2);

        // Circuit-level attributes stay editable while locked (Digital's
        // circuit attribute dialog and view bookmarks behave the same way).
        doc.set_circuit_attribute("view0", AttrValue::text("x"))
            .unwrap();
        assert_eq!(doc.circuit().attributes.string("view0"), "x");
        doc.remove_circuit_attribute("view0").unwrap();
        assert!(doc.circuit().attributes.get("view0").is_none());

        doc.set_locked(false).unwrap();
        assert!(!doc.is_locked());
        doc.move_elements(&[0], 20, 0).unwrap();
        assert_eq!(doc.circuit().elements[0].pos, (620, 240));
    }

    #[test]
    fn locked_mode_is_undoable_and_persisted() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        let xml0 = doc.to_xml();
        doc.set_locked(false).unwrap();
        assert_eq!(doc.to_xml(), xml0);
        assert!(!doc.dirty);
        assert!(!doc.can_undo());

        doc.set_locked(true).unwrap();
        let xml_locked = doc.to_xml();
        let mut reparsed = SchematicDocument::from_xml(&xml_locked).unwrap();
        assert!(reparsed.is_locked());
        assert!(reparsed.move_elements(&[0], 10, 0).is_err());

        // Locking is undoable once the circuit is unlocked again.
        doc.set_locked(false).unwrap();
        assert!(!doc.is_locked());
        assert!(doc.undo());
        assert!(doc.is_locked());
        assert_eq!(doc.to_xml(), xml_locked);
        // While locked, undo/redo are rejected (matching Digital).
        assert!(!doc.undo());
        assert!(!doc.redo());
    }

    #[test]
    fn locked_mode_attribute_from_xml_is_recognized() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<circuit>
  <version>1</version>
  <attributes>
    <entry><string>lockedMode</string><boolean>true</boolean></entry>
  </attributes>
  <visualElements>
    <visualElement>
      <elementName>And</elementName>
      <elementAttributes/>
      <pos x="0" y="0"/>
    </visualElement>
  </visualElements>
  <wires/>
</circuit>"#;
        let mut doc = SchematicDocument::from_xml(xml).unwrap();
        assert!(doc.is_locked());
        assert!(doc.move_elements(&[0], 20, 0).is_err());
        assert!(doc.remove_elements(&[0]).is_err());
        assert!(doc.set_element_label(0, "X").is_err());
        assert_eq!(doc.circuit().elements.len(), 1);
    }

    #[test]
    fn circuit_attributes_roundtrip_and_remove() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        assert_eq!(doc.circuit().attributes.string("shapeType"), "CUSTOM");
        doc.set_circuit_attribute("view0", AttrValue::text("x"))
            .unwrap();
        assert_eq!(doc.circuit().attributes.string("view0"), "x");
        assert!(doc.to_xml().contains("<string>view0</string>"));
        doc.remove_circuit_attribute("view0").unwrap();
        assert!(doc.circuit().attributes.get("view0").is_none());
        assert!(doc.set_circuit_attribute("", AttrValue::text("x")).is_err());
        assert!(doc.remove_circuit_attribute("").is_err());
    }

    #[test]
    fn split_wire_splits_in_place_and_roundtrips() {
        let mut doc = SchematicDocument::new_empty();
        doc.add_wire((0, 0), (40, 0));
        let xml0 = doc.to_xml();
        let dirty_before = doc.dirty;
        let new_idx = doc.split_wire(0, (20, 0)).unwrap();
        assert_eq!(new_idx, 1);
        assert_eq!(doc.circuit().wires.len(), 2);
        assert_eq!(
            doc.circuit().wires[0],
            DigWire {
                p1: (0, 0),
                p2: (20, 0)
            }
        );
        assert_eq!(
            doc.circuit().wires[1],
            DigWire {
                p1: (20, 0),
                p2: (40, 0)
            }
        );
        let reparsed = SchematicDocument::from_xml(&doc.to_xml()).unwrap();
        assert_eq!(reparsed.circuit().wires, doc.circuit().wires);
        assert!(doc.undo());
        assert_eq!(doc.to_xml(), xml0);
        assert_eq!(doc.dirty, dirty_before);

        assert_eq!(doc.split_wire(0, (0, 0)), None);
        assert_eq!(doc.split_wire(0, (40, 0)), None);
        assert_eq!(doc.split_wire(9, (20, 0)), None);
        doc.set_locked(true).unwrap();
        assert_eq!(doc.split_wire(0, (20, 0)), None);
    }

    #[test]
    fn move_wire_point_moves_all_coincident_endpoints() {
        let mut doc = SchematicDocument::new_empty();
        doc.add_wire((0, 0), (40, 0));
        doc.add_wire((40, 0), (40, 40));
        doc.add_wire((40, 0), (80, 0));
        let xml0 = doc.to_xml();
        assert_eq!(doc.move_wire_point((40, 0), (60, 20)).unwrap(), 3);
        assert_eq!(
            doc.circuit().wires,
            vec![
                DigWire {
                    p1: (0, 0),
                    p2: (60, 20)
                },
                DigWire {
                    p1: (60, 20),
                    p2: (40, 40)
                },
                DigWire {
                    p1: (60, 20),
                    p2: (80, 0)
                },
            ]
        );
        let reparsed = SchematicDocument::from_xml(&doc.to_xml()).unwrap();
        assert_eq!(reparsed.circuit().wires, doc.circuit().wires);
        assert!(doc.undo());
        assert_eq!(doc.to_xml(), xml0);
        assert_eq!(doc.move_wire_point((99, 99), (0, 0)).unwrap(), 0);
        // Moving an endpoint onto the other endpoint removes the zero-length wire.
        assert_eq!(doc.move_wire_point((40, 0), (0, 0)).unwrap(), 3);
        assert_eq!(doc.circuit().wires.len(), 2);
    }

    #[test]
    fn move_wire_translates_wire_and_coincident_endpoints() {
        let mut doc = SchematicDocument::new_empty();
        doc.add_wire((0, 0), (40, 0));
        doc.add_wire((40, 0), (40, 40));
        doc.add_wire((0, 80), (80, 80));
        let xml0 = doc.to_xml();
        doc.move_wire(0, 0, 20).unwrap();
        assert_eq!(
            doc.circuit().wires,
            vec![
                DigWire {
                    p1: (0, 20),
                    p2: (40, 20)
                },
                DigWire {
                    p1: (40, 20),
                    p2: (40, 40)
                },
                DigWire {
                    p1: (0, 80),
                    p2: (80, 80)
                },
            ]
        );
        assert!(doc.undo());
        assert_eq!(doc.to_xml(), xml0);
        assert!(doc.move_wire(9, 0, 10).is_err());
        doc.set_locked(true).unwrap();
        assert!(doc.move_wire(0, 0, 10).is_err());
    }

    #[test]
    fn merge_wires_merges_collinear_adjacent_segments() {
        let mut doc = SchematicDocument::new_empty();
        doc.add_wire((0, 0), (20, 0));
        doc.add_wire((20, 0), (40, 0));
        let xml0 = doc.to_xml();
        assert_eq!(doc.merge_wires(0, 1), Some(0));
        assert_eq!(doc.circuit().wires.len(), 1);
        assert_eq!(
            doc.circuit().wires[0],
            DigWire {
                p1: (0, 0),
                p2: (40, 0)
            }
        );
        assert!(doc.undo());
        assert_eq!(doc.to_xml(), xml0);

        // Vertical and diagonal merges.
        let mut doc = SchematicDocument::new_empty();
        doc.add_wire((10, 0), (10, 20));
        doc.add_wire((10, 20), (10, 50));
        assert_eq!(doc.merge_wires(1, 0), Some(0));
        assert_eq!(
            doc.circuit().wires[0],
            DigWire {
                p1: (10, 0),
                p2: (10, 50)
            }
        );
        let mut doc = SchematicDocument::new_empty();
        doc.add_wire((0, 0), (20, 20));
        doc.add_wire((20, 20), (40, 40));
        assert_eq!(doc.merge_wires(0, 1), Some(0));
        assert_eq!(
            doc.circuit().wires[0],
            DigWire {
                p1: (0, 0),
                p2: (40, 40)
            }
        );

        // Non-collinear, disjoint, equal or invalid indices are rejected.
        let mut doc = SchematicDocument::new_empty();
        doc.add_wire((0, 0), (20, 0));
        doc.add_wire((20, 0), (20, 20));
        doc.add_wire((40, 0), (60, 0));
        assert_eq!(doc.merge_wires(0, 1), None);
        assert_eq!(doc.merge_wires(0, 2), None);
        assert_eq!(doc.merge_wires(0, 0), None);
        assert_eq!(doc.merge_wires(0, 9), None);
        assert_eq!(doc.circuit().wires.len(), 3);
        doc.set_locked(true).unwrap();
        assert_eq!(doc.merge_wires(0, 1), None);
    }

    #[test]
    fn merge_wire_segments_handles_overlap_and_orientation() {
        assert_eq!(
            merge_wire_segments(((0, 0), (20, 0)), ((10, 0), (30, 0))),
            Some(((0, 0), (30, 0)))
        );
        assert_eq!(
            merge_wire_segments(((0, 0), (20, 0)), ((20, 0), (40, 0))),
            Some(((0, 0), (40, 0)))
        );
        assert_eq!(
            merge_wire_segments(((0, 0), (20, 0)), ((30, 0), (40, 0))),
            None
        );
        assert_eq!(
            merge_wire_segments(((0, 0), (20, 0)), ((0, 10), (20, 10))),
            None
        );
        assert_eq!(
            merge_wire_segments(((0, 0), (20, 0)), ((20, 0), (20, 20))),
            None
        );
        assert_eq!(
            merge_wire_segments(((0, 0), (20, 20)), ((20, 20), (40, 40))),
            Some(((0, 0), (40, 40)))
        );
        assert_eq!(
            merge_wire_segments(((0, 0), (20, 20)), ((20, 0), (40, 20))),
            None
        );
        assert_eq!(
            merge_wire_segments(((5, 5), (5, 5)), ((0, 0), (10, 0))),
            None
        );
    }

    #[test]
    fn pipette_copy_attributes_preserves_target_identity() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        doc.set_element_label(1, "DST").unwrap();
        doc.set_element_attribute(1, "rotation", AttrValue::text("2"))
            .unwrap();
        let xml0 = doc.to_xml();
        doc.copy_element_attributes(0, 1).unwrap();
        let dst = &doc.circuit().elements[1];
        assert_eq!(dst.element_name, "Not");
        assert_eq!(dst.pos, (800, 240));
        assert_eq!(dst.attributes.label(), "DST");
        assert_eq!(dst.attributes.rotation(), 2);
        assert_eq!(dst.attributes.bits(), 4);
        assert!(dst.attributes.get("unknownAttr").is_some());
        assert_eq!(doc.circuit().elements[0].attributes.label(), "G1");
        assert!(doc.to_xml().contains("<unknownType"));
        assert!(doc.to_xml().contains("<int>4</int>"));
        assert!(doc.undo());
        assert_eq!(doc.to_xml(), xml0);

        // Source and destination must be valid and the circuit unlocked.
        assert!(doc.copy_element_attributes(0, 9).is_err());
        assert!(doc.copy_element_attributes(9, 0).is_err());
        assert!(doc.copy_element_attributes(0, 0).is_ok());
        doc.set_locked(true).unwrap();
        assert_eq!(
            doc.copy_element_attributes(0, 1),
            Err(LOCKED_ERROR.to_string())
        );

        // A target without Label/rotation keeps its defaults (empty label,
        // rotation 0) instead of inheriting the source's values.
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        doc.copy_element_attributes(0, 1).unwrap();
        let dst = &doc.circuit().elements[1];
        assert_eq!(dst.attributes.label(), "");
        assert_eq!(dst.attributes.rotation(), 3);
        assert_eq!(dst.attributes.bits(), 4);
    }

    #[test]
    fn pipette_replace_type_keeps_position_label_rotation_and_wires() {
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        doc.set_element_label(1, "DST").unwrap();
        doc.set_element_attribute(1, "rotation", AttrValue::text("2"))
            .unwrap();
        let xml0 = doc.to_xml();
        let wires0 = doc.circuit().wires.clone();
        doc.replace_element_type(1, 0).unwrap();
        let dst = &doc.circuit().elements[1];
        assert_eq!(dst.element_name, "And");
        assert_eq!(dst.pos, (800, 240));
        assert_eq!(dst.attributes.label(), "DST");
        assert_eq!(dst.attributes.rotation(), 2);
        assert_eq!(dst.attributes.bits(), 4);
        assert!(dst.attributes.get("unknownAttr").is_some());
        assert_eq!(doc.circuit().wires, wires0);
        let reparsed = SchematicDocument::from_xml(&doc.to_xml()).unwrap();
        assert_eq!(reparsed.circuit().elements[1].element_name, "And");
        assert_eq!(reparsed.circuit().elements[1].attributes.label(), "DST");
        assert!(doc.undo());
        assert_eq!(doc.to_xml(), xml0);

        assert!(doc.replace_element_type(9, 0).is_err());
        assert!(doc.replace_element_type(1, 9).is_err());
        assert!(doc.replace_element_type(1, 1).is_ok());
        doc.set_locked(true).unwrap();
        assert_eq!(
            doc.replace_element_type(1, 0),
            Err(LOCKED_ERROR.to_string())
        );

        // Target defaults are preserved when it has no Label/rotation entries.
        let mut doc = SchematicDocument::from_xml(SAMPLE).unwrap();
        doc.replace_element_type(1, 0).unwrap();
        let dst = &doc.circuit().elements[1];
        assert_eq!(dst.element_name, "And");
        assert_eq!(dst.attributes.label(), "");
        assert_eq!(dst.attributes.rotation(), 3);
        assert_eq!(dst.attributes.bits(), 4);
    }

    #[test]
    fn clipboard_circuit_parses_full_dig_and_rejects_garbage() {
        let file = parse_clipboard_circuit(SAMPLE).unwrap();
        assert!(!file.circuit().elements.is_empty());
        assert!(parse_clipboard_circuit("").is_err());
        assert!(parse_clipboard_circuit("not xml").is_err());
        assert!(parse_clipboard_circuit("<circuit><version>1</version></circuit>").is_err());
    }

    #[test]
    fn auto_wire_connects_adjacent_compatible_pins_only() {
        let mut doc = SchematicDocument::new_empty();
        doc.add_element("In", (0, 0), &[]);
        doc.add_element("Out", (20, 0), &[]);
        assert_eq!(doc.auto_wire_placed_element(1).unwrap(), 1);
        assert_eq!(doc.circuit().wires.len(), 1);
        let w = &doc.circuit().wires[0];
        assert!((w.p1 == (0, 0) && w.p2 == (20, 0)) || (w.p1 == (20, 0) && w.p2 == (0, 0)));
        // Second call finds the existing wire and adds nothing.
        assert_eq!(doc.auto_wire_placed_element(1).unwrap(), 0);
        // Two outputs facing each other are not wired.
        let mut doc = SchematicDocument::new_empty();
        doc.add_element("In", (0, 0), &[]);
        doc.add_element("In", (20, 0), &[]);
        assert_eq!(doc.auto_wire_placed_element(1).unwrap(), 0);
        assert!(doc.circuit().wires.is_empty());
        // Out of bounds fails.
        assert!(doc.auto_wire_placed_element(9).is_err());
    }

    #[test]
    fn tunnel_rename_renames_all_tunnels_and_optional_labels() {
        let mut doc = SchematicDocument::new_empty();
        let tunnel = |name: &str| vec![("NetName".to_string(), AttrValue::Text(name.to_string()))];
        doc.add_element("Tunnel", (0, 0), &tunnel("A"));
        doc.add_element("Tunnel", (0, 100), &tunnel("A"));
        doc.add_element("Tunnel", (0, 200), &tunnel("B"));
        doc.add_element(
            "Out",
            (100, 0),
            &[("Label".to_string(), AttrValue::Text("A".to_string()))],
        );
        assert_eq!(doc.unpaired_tunnels(), vec!["B".to_string()]);
        let changed = doc.rename_tunnel_with_labels("A", "X", false).unwrap();
        assert_eq!(changed, 2);
        let names: Vec<String> = doc
            .circuit()
            .elements
            .iter()
            .filter(|e| e.element_name == "Tunnel")
            .map(|e| e.attributes.string("NetName"))
            .collect();
        assert_eq!(names, vec!["X", "X", "B"]);
        assert_eq!(doc.circuit().elements[3].attributes.string("Label"), "A");
        let changed = doc.rename_tunnel_with_labels("X", "Y", true).unwrap();
        assert_eq!(changed, 2);
        assert_eq!(doc.circuit().elements[3].attributes.string("Label"), "A");
        let changed = doc.rename_tunnel_with_labels("A", "Z", true).unwrap();
        assert_eq!(changed, 1);
        assert_eq!(doc.circuit().elements[3].attributes.string("Label"), "Z");
        assert_eq!(doc.rename_tunnel_with_labels("Y", "Y", true).unwrap(), 0);
    }

    #[test]
    fn subcircuit_source_path_resolves_relative_to_document() {
        let mut doc = SchematicDocument::new_empty();
        doc.add_element("sub.dig", (0, 0), &[]);
        doc.add_element("And", (0, 100), &[]);
        assert_eq!(doc.subcircuit_source_path(1), None);
        assert_eq!(doc.subcircuit_source_path(0), None);
        doc.path = Some(PathBuf::from("C:/work/main.dig"));
        assert_eq!(
            doc.subcircuit_source_path(0),
            Some(PathBuf::from("C:/work/sub.dig"))
        );
        assert_eq!(doc.subcircuit_source_path(9), None);
    }

    #[test]
    fn moving_onto_same_type_element_swaps_positions() {
        let mut doc = SchematicDocument::new_empty();
        doc.add_element("And", (0, 0), &[]);
        doc.add_element("And", (100, 0), &[]);
        doc.add_element("Or", (200, 0), &[]);
        assert!(!doc.swap_elements_on_overlap(0, 50, 0).unwrap());
        assert!(doc.swap_elements_on_overlap(0, 100, 0).unwrap());
        assert_eq!(doc.circuit().elements[0].pos, (100, 0));
        assert_eq!(doc.circuit().elements[1].pos, (0, 0));
        // Different type: no swap.
        assert!(!doc.swap_elements_on_overlap(0, 100, 0).unwrap());
        assert!(doc.swap_elements_on_overlap(9, 0, 0).is_err());
    }

    #[test]
    fn copied_labels_are_renamed_on_collision() {
        let mut existing = Vec::new();
        let mut el = DigElement {
            element_name: "In".to_string(),
            attributes: Attrs::new(),
            pos: (0, 0),
        };
        el.attributes
            .insert("Label", AttrValue::Text("A1".to_string()));
        existing.push(el.clone());
        el.attributes
            .insert("Label", AttrValue::Text("A2".to_string()));
        existing.push(el.clone());
        let mut copied = vec![el.clone(), el.clone()];
        copied[0]
            .attributes
            .insert("Label", AttrValue::Text("A1".to_string()));
        copied[1]
            .attributes
            .insert("Label", AttrValue::Text("A2".to_string()));
        rename_copied_labels(&mut copied, &existing);
        assert_eq!(copied[0].attributes.string("Label"), "A3");
        assert_eq!(copied[1].attributes.string("Label"), "A4");
        // Non-colliding labels stay untouched.
        let mut fresh = vec![el.clone()];
        fresh[0]
            .attributes
            .insert("Label", AttrValue::Text("B1".to_string()));
        rename_copied_labels(&mut fresh, &existing);
        assert_eq!(fresh[0].attributes.string("Label"), "B1");
        // Labels without trailing digits are ignored.
        assert!(LabelInstance::parse("In", "A").is_none());
        assert!(LabelInstance::parse("In", "").is_none());
        let li = LabelInstance::parse("In", "Q_12").unwrap();
        assert_eq!(li.prefix, "Q_");
        assert_eq!(li.number, 12);
        assert_eq!(li.label(13), "Q_13");
    }

    #[test]
    fn paste_renaming_labels_renames_colliding_elements() {
        let mut doc = SchematicDocument::new_empty();
        doc.add_element(
            "In",
            (0, 0),
            &[("Label".to_string(), AttrValue::Text("A1".to_string()))],
        );
        let fragment = doc.copy_selection(&[0]);
        let new_indices = doc.paste_renaming_labels(&fragment, (0, 100));
        assert_eq!(new_indices.len(), 1);
        assert_eq!(
            doc.circuit().elements[new_indices[0]]
                .attributes
                .string("Label"),
            "A2"
        );
    }

    #[test]
    fn program_element_toggles_blown_and_restore_all_fuses() {
        let mut doc = SchematicDocument::new_empty();
        doc.add_element("Fuse", (0, 0), &[]);
        doc.add_element("DiodeForward", (0, 100), &[]);
        doc.add_element("And", (0, 200), &[]);
        assert_eq!(doc.program_element(0).unwrap(), Some(true));
        assert!(doc.circuit().elements[0].attributes.bool_or("Blown", false));
        assert_eq!(doc.program_element(0).unwrap(), Some(false));
        assert!(!doc.circuit().elements[0].attributes.bool_or("Blown", false));
        assert_eq!(doc.program_element(2).unwrap(), None);
        doc.program_element(0).unwrap();
        doc.program_element(1).unwrap();
        assert_eq!(doc.restore_all_fuses().unwrap(), 2);
        assert!(!doc.circuit().elements[0].attributes.bool_or("Blown", false));
        assert!(!doc.circuit().elements[1].attributes.bool_or("Blown", false));
        // Programming is allowed even when the circuit is locked.
        doc.set_locked(true).unwrap();
        assert_eq!(doc.program_element(0).unwrap(), Some(true));
    }
}
