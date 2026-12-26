//! Pin numbering wizard and label tools (EDIT-10).
//!
//! Ports Java `NumberingWizard`, `LabelGenerator` and the special edit menu
//! actions (`menu_addPrefix`, `menu_removePrefix`, `menu_removePinNumbers`,
//! `menu_labelPins`). The wizard is a pure controller: it produces
//! [`NumberingChange`]s in selection order, which the shell applies to the
//! document with [`apply_changes`].

use digital_core::attrs::AttrValue;
use digital_formats::CircuitData;

use crate::document::SchematicDocument;

/// Attribute key holding a pin number (`Keys.PINNUMBER`).
pub const PIN_NUMBER_KEY: &str = "PinNumber";
/// Attribute key holding an element label (`Keys.LABEL`).
pub const LABEL_KEY: &str = "Label";

/// What the wizard writes to each accepted element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NumberingTarget {
    /// Pin numbers for `In`, `Clock` and `Out` elements (Java `NumberingWizard`).
    #[default]
    PinNumber,
    /// Labels for `In` and `Out` elements.
    Label,
}

impl NumberingTarget {
    pub fn key(self) -> &'static str {
        match self {
            NumberingTarget::PinNumber => PIN_NUMBER_KEY,
            NumberingTarget::Label => LABEL_KEY,
        }
    }

    fn accepts(self, element_name: &str) -> bool {
        match self {
            NumberingTarget::PinNumber => matches!(element_name, "In" | "Clock" | "Out"),
            NumberingTarget::Label => matches!(element_name, "In" | "Out"),
        }
    }
}

/// Configuration of the numbering wizard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberingOptions {
    pub prefix: String,
    pub start: u32,
    pub step: u32,
    /// Leave elements that already have a non-empty value untouched (and do
    /// not consume a number for them).
    pub skip_named: bool,
    pub target: NumberingTarget,
}

impl Default for NumberingOptions {
    fn default() -> Self {
        Self {
            prefix: String::new(),
            start: 1,
            step: 1,
            skip_named: false,
            target: NumberingTarget::PinNumber,
        }
    }
}

/// One attribute change produced by the wizard or a label tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberingChange {
    pub element: usize,
    pub key: &'static str,
    pub old: String,
    pub new: String,
}

/// Stateful pin-numbering wizard (Java `NumberingWizard`).
#[derive(Clone, Debug)]
pub struct NumberingWizard {
    options: NumberingOptions,
    next: u32,
    active: bool,
    applied: Vec<NumberingChange>,
}

impl Default for NumberingWizard {
    fn default() -> Self {
        Self::new(NumberingOptions::default())
    }
}

impl NumberingWizard {
    pub fn new(options: NumberingOptions) -> Self {
        let next = options.start;
        Self {
            options,
            next,
            active: false,
            applied: Vec::new(),
        }
    }

    pub fn with_defaults() -> Self {
        Self::default()
    }

    pub fn options(&self) -> &NumberingOptions {
        &self.options
    }

    /// Replaces the options and resets the wizard state.
    pub fn set_options(&mut self, options: NumberingOptions) {
        self.next = options.start;
        self.options = options;
        self.applied.clear();
    }

    /// Number that will be assigned to the next accepted element.
    pub fn next_number(&self) -> u32 {
        self.next
    }

    /// True while the wizard is active (Java `activateWizard`).
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Activates the wizard (Java `start`).
    pub fn start(&mut self) {
        self.active = true;
    }

    /// Deactivates the wizard (Java `deactivateWizard`).
    pub fn stop(&mut self) {
        self.active = false;
    }

    /// Changes applied by this wizard so far.
    pub fn applied(&self) -> &[NumberingChange] {
        &self.applied
    }

    /// Resets the next number and clears the applied list.
    pub fn reset(&mut self) {
        self.next = self.options.start;
        self.applied.clear();
    }

    /// Java `NumberingWizard.notify(clicked)`: accepts one element in click
    /// order and returns the change, or `None` when the element is not
    /// eligible (or skipped because it is already named).
    pub fn accept(
        &mut self,
        circuit: &CircuitData,
        element_index: usize,
    ) -> Option<NumberingChange> {
        let element = circuit.elements.get(element_index)?;
        if !self.options.target.accepts(&element.element_name) {
            return None;
        }
        let key = self.options.target.key();
        let old = element.attributes.string(key);
        if self.options.skip_named && !old.trim().is_empty() {
            return None;
        }
        let number = self.next;
        self.next = self.next.saturating_add(self.options.step);
        let new = format!("{}{}", self.options.prefix, number);
        let change = NumberingChange {
            element: element_index,
            key,
            old,
            new,
        };
        self.applied.push(change.clone());
        Some(change)
    }

    /// Accepts the selected elements in selection order.
    pub fn apply_selection(
        &mut self,
        circuit: &CircuitData,
        selection: &[usize],
    ) -> Vec<NumberingChange> {
        let mut changes = Vec::new();
        for &index in selection {
            if let Some(change) = self.accept(circuit, index) {
                changes.push(change);
            }
        }
        changes
    }

    /// Computes the changes for `selection` without mutating the wizard.
    pub fn preview(&self, circuit: &CircuitData, selection: &[usize]) -> Vec<NumberingChange> {
        let mut clone = self.clone();
        clone.apply_selection(circuit, selection)
    }
}

/// Applies changes to a document, returning the number of attributes written.
pub fn apply_changes(
    doc: &mut SchematicDocument,
    changes: &[NumberingChange],
) -> Result<usize, String> {
    let mut count = 0usize;
    for change in changes {
        doc.set_element_attribute(
            change.element,
            change.key,
            AttrValue::text(change.new.clone()),
        )?;
        count += 1;
    }
    Ok(count)
}

/// Applies changes directly to a `CircuitData` (used by tests and previews).
pub fn apply_changes_to_circuit(circuit: &mut CircuitData, changes: &[NumberingChange]) {
    for change in changes {
        if let Some(element) = circuit.elements.get_mut(change.element) {
            element
                .attributes
                .insert(change.key, AttrValue::text(change.new.clone()));
        }
    }
}

/// Java `LabelGenerator`: cycles through `chars`, appending the round number
/// from the second round on (`A`, `B`, `A2`, `B2`, …).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelGenerator {
    chars: Vec<char>,
    count: usize,
}

impl LabelGenerator {
    pub fn new(chars: &[char]) -> Self {
        Self {
            chars: chars.to_vec(),
            count: 0,
        }
    }

    pub fn from_chars(chars: &str) -> Self {
        Self::new(&chars.chars().collect::<Vec<_>>())
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn reset(&mut self) {
        self.count = 0;
    }

    pub fn create_label(&mut self) -> String {
        if self.chars.is_empty() {
            return String::new();
        }
        let ind = self.count % self.chars.len();
        let suf = self.count / self.chars.len();
        self.count += 1;
        if suf > 0 {
            format!("{}{}", self.chars[ind], suf + 1)
        } else {
            self.chars[ind].to_string()
        }
    }
}

/// Java `CircuitComponent.labelPins`: labels every unlabeled `In` with
/// `A..H` and every unlabeled `Out` with `Y, X, Z, U, V`.
pub fn label_pins(circuit: &CircuitData) -> Vec<NumberingChange> {
    let mut in_gen = LabelGenerator::new(&['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H']);
    let mut out_gen = LabelGenerator::new(&['Y', 'X', 'Z', 'U', 'V']);
    let mut changes = Vec::new();
    for (index, element) in circuit.elements.iter().enumerate() {
        let old = element.attributes.string(LABEL_KEY);
        if !old.is_empty() {
            continue;
        }
        let new = match element.element_name.as_str() {
            "In" => in_gen.create_label(),
            "Out" => out_gen.create_label(),
            _ => continue,
        };
        changes.push(NumberingChange {
            element: index,
            key: LABEL_KEY,
            old,
            new,
        });
    }
    changes
}

/// Java `menu_addPrefix`: prepends `prefix` to the labels of selected
/// `In`/`Out` elements.
pub fn add_prefix(
    circuit: &CircuitData,
    selection: &[usize],
    prefix: &str,
) -> Vec<NumberingChange> {
    if prefix.is_empty() {
        return Vec::new();
    }
    let mut changes = Vec::new();
    for &index in selection {
        let Some(element) = circuit.elements.get(index) else {
            continue;
        };
        if !matches!(element.element_name.as_str(), "In" | "Out") {
            continue;
        }
        let old = element.attributes.string(LABEL_KEY);
        changes.push(NumberingChange {
            element: index,
            key: LABEL_KEY,
            old: old.clone(),
            new: format!("{prefix}{old}"),
        });
    }
    changes
}

/// Java `menu_removePrefix`: removes the first character of the labels of
/// selected `In`/`Out` elements (labels of length 1 are left alone).
pub fn remove_prefix(circuit: &CircuitData, selection: &[usize]) -> Vec<NumberingChange> {
    let mut changes = Vec::new();
    for &index in selection {
        let Some(element) = circuit.elements.get(index) else {
            continue;
        };
        if !matches!(element.element_name.as_str(), "In" | "Out") {
            continue;
        }
        let old = element.attributes.string(LABEL_KEY);
        if old.chars().count() <= 1 {
            continue;
        }
        let new: String = old.chars().skip(1).collect();
        changes.push(NumberingChange {
            element: index,
            key: LABEL_KEY,
            old,
            new,
        });
    }
    changes
}

/// Java `menu_removePinNumbers`: clears `PinNumber` on every `In`, `Clock`
/// and `Out` element that has one.
pub fn remove_pin_numbers(circuit: &CircuitData) -> Vec<NumberingChange> {
    let mut changes = Vec::new();
    for (index, element) in circuit.elements.iter().enumerate() {
        if !matches!(element.element_name.as_str(), "In" | "Clock" | "Out") {
            continue;
        }
        let old = element.attributes.string(PIN_NUMBER_KEY);
        if old.is_empty() {
            continue;
        }
        changes.push(NumberingChange {
            element: index,
            key: PIN_NUMBER_KEY,
            old,
            new: String::new(),
        });
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_formats::dig::DigFile;

    const CIRCUIT: &str = r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>In</elementName><elementAttributes>
<entry><string>Label</string><string>A</string></entry>
<entry><string>PinNumber</string><string>1</string></entry>
</elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes>
<entry><string>Label</string><string>B</string></entry>
</elementAttributes><pos x="0" y="100"/></visualElement>
<visualElement><elementName>Clock</elementName><elementAttributes>
<entry><string>Label</string><string>C</string></entry>
</elementAttributes><pos x="0" y="200"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes>
<entry><string>Label</string><string>Y</string></entry>
</elementAttributes><pos x="200" y="0"/></visualElement>
<visualElement><elementName>And</elementName><elementAttributes>
<entry><string>Inputs</string><string>2</string></entry>
</elementAttributes><pos x="100" y="50"/></visualElement>
</visualElements></circuit>"#;

    fn circuit() -> CircuitData {
        DigFile::parse(CIRCUIT, None).unwrap().circuit()
    }

    #[test]
    fn wizard_numbers_pins_in_click_order() {
        let circuit = circuit();
        let mut wizard = NumberingWizard::with_defaults();
        assert!(!wizard.is_active());
        wizard.start();
        assert!(wizard.is_active());
        assert_eq!(wizard.next_number(), 1);

        let first = wizard.accept(&circuit, 1).unwrap();
        assert_eq!(first.element, 1);
        assert_eq!(first.key, PIN_NUMBER_KEY);
        assert_eq!(first.old, "");
        assert_eq!(first.new, "1");
        assert_eq!(wizard.next_number(), 2);

        let clock = wizard.accept(&circuit, 2).unwrap();
        assert_eq!(clock.new, "2");
        let out = wizard.accept(&circuit, 3).unwrap();
        assert_eq!(out.new, "3");
        // Gates are not numbered.
        assert!(wizard.accept(&circuit, 4).is_none());
        assert_eq!(wizard.next_number(), 4);
        assert_eq!(wizard.applied().len(), 3);

        wizard.stop();
        assert!(!wizard.is_active());
        wizard.reset();
        assert_eq!(wizard.next_number(), 1);
        assert!(wizard.applied().is_empty());
    }

    #[test]
    fn wizard_supports_prefix_start_step_and_skip_named() {
        let circuit = circuit();
        let options = NumberingOptions {
            prefix: "P".to_string(),
            start: 5,
            step: 2,
            skip_named: true,
            target: NumberingTarget::PinNumber,
        };
        let mut wizard = NumberingWizard::new(options);
        // Element 0 already has PinNumber "1": skipped without consuming 5.
        assert!(wizard.accept(&circuit, 0).is_none());
        assert_eq!(wizard.next_number(), 5);
        let second = wizard.accept(&circuit, 1).unwrap();
        assert_eq!(second.new, "P5");
        let out = wizard.accept(&circuit, 3).unwrap();
        assert_eq!(out.new, "P7");
        assert_eq!(wizard.next_number(), 9);
    }

    #[test]
    fn wizard_can_rename_labels() {
        let circuit = circuit();
        let options = NumberingOptions {
            prefix: "in".to_string(),
            start: 10,
            step: 1,
            skip_named: false,
            target: NumberingTarget::Label,
        };
        let mut wizard = NumberingWizard::new(options);
        let changes = wizard.apply_selection(&circuit, &[3, 0, 1, 2, 4]);
        assert_eq!(changes.len(), 3);
        assert_eq!(changes[0].element, 3);
        assert_eq!(changes[0].key, LABEL_KEY);
        assert_eq!(changes[0].old, "Y");
        assert_eq!(changes[0].new, "in10");
        assert_eq!(changes[1].new, "in11");
        assert_eq!(changes[2].new, "in12");
    }

    #[test]
    fn preview_does_not_mutate_wizard() {
        let circuit = circuit();
        let mut wizard = NumberingWizard::with_defaults();
        let preview = wizard.preview(&circuit, &[1, 3]);
        assert_eq!(preview.len(), 2);
        assert_eq!(preview[0].new, "1");
        assert_eq!(preview[1].new, "2");
        assert_eq!(wizard.next_number(), 1);
        assert!(wizard.applied().is_empty());
        let applied = wizard.apply_selection(&circuit, &[1, 3]);
        assert_eq!(applied, preview);
        assert_eq!(wizard.next_number(), 3);
    }

    #[test]
    fn apply_changes_updates_document_and_circuit() {
        let circuit = circuit();
        let mut wizard = NumberingWizard::with_defaults();
        let changes = wizard.apply_selection(&circuit, &[1, 3]);
        let mut doc = SchematicDocument::from_xml(CIRCUIT).unwrap();
        assert_eq!(apply_changes(&mut doc, &changes).unwrap(), 2);
        assert_eq!(
            doc.circuit().elements[1].attributes.string(PIN_NUMBER_KEY),
            "1"
        );
        assert_eq!(
            doc.circuit().elements[3].attributes.string(PIN_NUMBER_KEY),
            "2"
        );
        assert_eq!(
            doc.circuit().elements[0].attributes.string(PIN_NUMBER_KEY),
            "1"
        );

        let mut updated = circuit;
        apply_changes_to_circuit(&mut updated, &changes);
        assert_eq!(updated.elements[1].attributes.string(PIN_NUMBER_KEY), "1");
        assert_eq!(updated.elements[3].attributes.string(PIN_NUMBER_KEY), "2");
    }

    #[test]
    fn label_generator_cycles_with_suffix() {
        let mut generator = LabelGenerator::from_chars("AB");
        assert_eq!(generator.create_label(), "A");
        assert_eq!(generator.create_label(), "B");
        assert_eq!(generator.create_label(), "A2");
        assert_eq!(generator.create_label(), "B2");
        assert_eq!(generator.create_label(), "A3");
        assert_eq!(generator.count(), 5);
        generator.reset();
        assert_eq!(generator.create_label(), "A");
        let mut empty = LabelGenerator::new(&[]);
        assert_eq!(empty.create_label(), "");
    }

    #[test]
    fn label_pins_uses_java_generators() {
        let xml = r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>X</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string></string></entry></elementAttributes><pos x="0" y="100"/></visualElement>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string></string></entry></elementAttributes><pos x="0" y="200"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string></string></entry></elementAttributes><pos x="200" y="0"/></visualElement>
<visualElement><elementName>Out</elementName><elementAttributes><entry><string>Label</string><string></string></entry></elementAttributes><pos x="200" y="100"/></visualElement>
<visualElement><elementName>Clock</elementName><elementAttributes><entry><string>Label</string><string></string></entry></elementAttributes><pos x="0" y="300"/></visualElement>
</visualElements></circuit>"#;
        let circuit = DigFile::parse(xml, None).unwrap().circuit();
        let changes = label_pins(&circuit);
        assert_eq!(changes.len(), 4);
        assert_eq!((changes[0].element, changes[0].new.as_str()), (1, "A"));
        assert_eq!((changes[1].element, changes[1].new.as_str()), (2, "B"));
        assert_eq!((changes[2].element, changes[2].new.as_str()), (3, "Y"));
        assert_eq!((changes[3].element, changes[3].new.as_str()), (4, "X"));
    }

    #[test]
    fn prefix_and_pin_number_tools() {
        let circuit = circuit();
        let added = add_prefix(&circuit, &[0, 1, 3, 4], "in_");
        assert_eq!(added.len(), 3);
        assert_eq!(added[0].new, "in_A");
        assert_eq!(added[1].new, "in_B");
        assert_eq!(added[2].new, "in_Y");
        assert!(add_prefix(&circuit, &[0], "").is_empty());

        // Single-character labels are left alone (Java `l.length() > 1`).
        assert!(remove_prefix(&circuit, &[0, 1, 3]).is_empty());

        let mut prefixed = circuit.clone();
        apply_changes_to_circuit(&mut prefixed, &added);
        let removed = remove_prefix(&prefixed, &[0, 1, 3]);
        assert_eq!(removed.len(), 3);
        assert_eq!(removed[0].new, "n_A");
        assert_eq!(removed[1].new, "n_B");
        assert_eq!(removed[2].new, "n_Y");

        let single = DigFile::parse(
            r#"<circuit><version>1</version><visualElements>
<visualElement><elementName>In</elementName><elementAttributes><entry><string>Label</string><string>A</string></entry></elementAttributes><pos x="0" y="0"/></visualElement>
</visualElements></circuit>"#,
            None,
        )
        .unwrap()
        .circuit();
        assert!(remove_prefix(&single, &[0]).is_empty());

        let cleared = remove_pin_numbers(&circuit);
        assert_eq!(cleared.len(), 1);
        assert_eq!(cleared[0].element, 0);
        assert_eq!(cleared[0].key, PIN_NUMBER_KEY);
        assert_eq!(cleared[0].old, "1");
        assert_eq!(cleared[0].new, "");
    }
}
