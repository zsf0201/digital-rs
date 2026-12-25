//! Pin assignment helper (`builder/PinMap.java`).

use crate::error::PinMapError;
use crate::expression::Expression;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// Pin direction (`PinDescription.Direction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinDirection {
    Input,
    Output,
    Both,
}

#[derive(Clone, Debug)]
struct Pin {
    num: i32,
    direction: PinDirection,
}

/// Name cleanup shared by `CleanNameBuilder` and its `PinMap`
/// (`CleanNameBuilder.checkName`).
#[derive(Clone, Debug, Default)]
pub struct NameCleaner {
    name_map: HashMap<String, String>,
    names_used_lower: HashSet<String>,
}

impl NameCleaner {
    pub fn check_name(&mut self, name: &str) -> String {
        if let Some(n) = self.name_map.get(name) {
            return n.clone();
        }
        let filtered: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let mut n = if filtered.is_empty() {
            "X".to_string()
        } else {
            filtered
        };
        let ln = n.to_lowercase();
        if self.names_used_lower.contains(&ln) {
            let mut num = 1;
            while self.names_used_lower.contains(&format!("{ln}{num}")) {
                num += 1;
            }
            n = format!("{n}{num}");
        }
        self.name_map.insert(name.to_string(), n.clone());
        self.names_used_lower.insert(n.to_lowercase());
        n
    }
}

#[derive(Debug, Default)]
struct PinMapData {
    pin_map: HashMap<String, i32>,
    avail_pins: Vec<Pin>,
    alias: Vec<HashSet<String>>,
    clock_pin: i32,
    rename: Option<Rc<RefCell<NameCleaner>>>,
}

/// Assigns symbolic names to pin numbers. Clones share the same mapping,
/// mirroring the Java reference semantics.
#[derive(Clone, Debug, Default)]
pub struct PinMap {
    inner: Rc<RefCell<PinMapData>>,
}

impl PinMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_rename(rename: Rc<RefCell<NameCleaner>>) -> Self {
        PinMap {
            inner: Rc::new(RefCell::new(PinMapData {
                rename: Some(rename),
                ..Default::default()
            })),
        }
    }

    pub fn set_avail_inputs(&mut self, pins: &[i32]) -> &mut Self {
        let mut d = self.inner.borrow_mut();
        for &p in pins {
            d.avail_pins.push(Pin {
                num: p,
                direction: PinDirection::Input,
            });
        }
        drop(d);
        self
    }

    pub fn set_avail_outputs(&mut self, pins: &[i32]) -> &mut Self {
        let mut d = self.inner.borrow_mut();
        for &p in pins {
            d.avail_pins.push(Pin {
                num: p,
                direction: PinDirection::Output,
            });
        }
        drop(d);
        self
    }

    pub fn set_avail_bidirectional(&mut self, pins: &[i32]) -> &mut Self {
        let mut d = self.inner.borrow_mut();
        for &p in pins {
            d.avail_pins.push(Pin {
                num: p,
                direction: PinDirection::Both,
            });
        }
        drop(d);
        self
    }

    pub fn assign_pin(&mut self, name: &str, pin: i32) -> Result<&mut Self, PinMapError> {
        let mut d = self.inner.borrow_mut();
        let name = match &d.rename {
            Some(r) => r.borrow_mut().check_name(name),
            None => name.to_string(),
        };
        if name.is_empty() {
            return Err(PinMapError::new(format!("No label for pin {pin}")));
        }
        if d.pin_map.contains_key(&name) {
            return Err(PinMapError::new(format!("Pin {name} assigned twice!")));
        }
        if d.pin_map.values().any(|&p| p == pin) {
            return Err(PinMapError::new(format!("Pin {pin} assigned twice!")));
        }
        d.pin_map.insert(name, pin);
        drop(d);
        Ok(self)
    }

    /// Parses assignments like `"a=5, Q_0=6"`.
    pub fn parse_string(&mut self, assignment: &str) -> Result<&mut Self, PinMapError> {
        for tok in assignment.split([',', ';']) {
            let tok = tok.trim();
            if tok.is_empty() {
                continue;
            }
            let Some(p) = tok.find('=') else {
                return Err(PinMapError::new("No = found!"));
            };
            let name = tok[..p].trim().to_string();
            let num_str = tok[p + 1..].trim();
            let num = num_str.parse::<i32>().map_err(|_| {
                PinMapError::new(format!("The pin number {num_str} is not an integer!"))
            })?;
            self.assign_pin(&name, num)?;
        }
        Ok(self)
    }

    /// Checks whether `expression` is a simple variable alias and records it.
    pub fn is_simple_alias(
        &mut self,
        name: &str,
        expression: &Expression,
        sequential_vars: Option<&HashSet<String>>,
    ) -> bool {
        let Some(al) = expression.variable_name() else {
            return false;
        };
        if let Some(seq) = sequential_vars
            && !seq.contains(al)
        {
            return false;
        }
        let mut d = self.inner.borrow_mut();
        let found = d
            .alias
            .iter()
            .position(|s| s.contains(name) || s.contains(al));
        let idx = match found {
            Some(i) => i,
            None => {
                d.alias.push(HashSet::new());
                d.alias.len() - 1
            }
        };
        d.alias[idx].insert(name.to_string());
        d.alias[idx].insert(al.to_string());
        true
    }

    pub fn add_all(
        &mut self,
        pin_map: &BTreeMap<String, String>,
    ) -> Result<&mut Self, PinMapError> {
        for (k, v) in pin_map {
            let num = v
                .parse::<i32>()
                .map_err(|_| PinMapError::new(format!("The pin number {v} is not an integer!")))?;
            self.assign_pin(k, num)?;
        }
        Ok(self)
    }

    fn search_first_free_pin(&mut self, direction: PinDirection, name: &str) -> Option<i32> {
        let mut d = self.inner.borrow_mut();
        for pin in &d.avail_pins {
            if !d.pin_map.values().any(|&p| p == pin.num)
                && (pin.direction == direction || pin.direction == PinDirection::Both)
            {
                let num = pin.num;
                d.pin_map.insert(name.to_string(), num);
                return Some(num);
            }
        }
        None
    }

    fn is_available(&self, direction: PinDirection, p: i32) -> bool {
        let d = self.inner.borrow();
        for pin in &d.avail_pins {
            if pin.num == p {
                return pin.direction == direction || pin.direction == PinDirection::Both;
            }
        }
        false
    }

    fn search_pin_with_alias(&self, pin_name: &str) -> Option<i32> {
        let d = self.inner.borrow();
        for alias_set in &d.alias {
            if alias_set.contains(pin_name) {
                for n in alias_set {
                    if let Some(&p) = d.pin_map.get(n) {
                        return Some(p);
                    }
                }
            }
        }
        d.pin_map.get(pin_name).copied()
    }

    fn get_pin_for(&mut self, name: &str, direction: PinDirection) -> Result<i32, PinMapError> {
        let mut p = self.search_pin_with_alias(name);
        if p.is_none() {
            p = self.search_first_free_pin(direction, name);
        }
        match p {
            None => {
                if direction == PinDirection::Input {
                    Err(PinMapError::new("Too many inputs used!"))
                } else {
                    Err(PinMapError::new("Too many outputs used!"))
                }
            }
            Some(pin) => {
                if !self.is_available(direction, pin) {
                    if direction == PinDirection::Input {
                        Err(PinMapError::new(format!("Pin {pin} is not an input!")))
                    } else {
                        Err(PinMapError::new(format!("Pin {pin} is not an output!")))
                    }
                } else {
                    Ok(pin)
                }
            }
        }
    }

    pub fn get_input_for(&mut self, name: &str) -> Result<i32, PinMapError> {
        self.get_pin_for(name, PinDirection::Input)
    }

    pub fn get_output_for(&mut self, name: &str) -> Result<i32, PinMapError> {
        self.get_pin_for(name, PinDirection::Output)
    }

    /// Returns the assigned output pin or `-1` when not assigned.
    pub fn is_output_assigned(&self, name: &str) -> Result<i32, PinMapError> {
        match self.search_pin_with_alias(name) {
            None => Ok(-1),
            Some(p) => {
                if !self.is_available(PinDirection::Output, p) {
                    Err(PinMapError::new(format!("Pin {p} is not an output!")))
                } else {
                    Ok(p)
                }
            }
        }
    }

    pub fn get_clock_pin(&self) -> i32 {
        self.inner.borrow().clock_pin
    }

    pub fn set_clock_pin(&mut self, clock_pin: i32) -> &mut Self {
        if clock_pin > 0 {
            self.inner.borrow_mut().clock_pin = clock_pin;
        }
        self
    }

    pub fn assignments(&self) -> HashMap<String, i32> {
        self.inner.borrow().pin_map.clone()
    }
}
