//! Expression collectors and name cleanup (`builder/BuilderCollector.java`,
//! `builder/BuilderCollectorGAL.java`, `builder/CleanNameBuilder.java`).

use super::pinmap::{NameCleaner, PinMap};
use crate::error::BuilderError;
use crate::expression::modify::{ExpressionModifier, modify_expression};
use crate::expression::{Expression, VariableVisitor};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

/// `BuilderInterface`.
pub trait BuilderInterface {
    fn add_combinatorial(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError>;
    fn add_sequential(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError>;
}

/// Collects expressions without building anything (`BuilderCollector`).
#[derive(Clone, Debug, Default)]
pub struct BuilderCollector {
    vars: VariableVisitor,
    outputs: Vec<String>,
    combinatorial: BTreeMap<String, Expression>,
    registered: BTreeMap<String, Expression>,
}

impl BuilderCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn outputs(&self) -> &[String] {
        &self.outputs
    }

    pub fn inputs(&self) -> Vec<String> {
        self.vars
            .variables()
            .iter()
            .filter(|v| !self.outputs.contains(v))
            .cloned()
            .collect()
    }

    pub fn combinatorial(&self) -> &BTreeMap<String, Expression> {
        &self.combinatorial
    }

    pub fn registered(&self) -> &BTreeMap<String, Expression> {
        &self.registered
    }

    pub fn remove_output(&mut self, name: &str) {
        self.outputs.retain(|o| o != name);
    }

    pub fn remove_combinatorial(&mut self, name: &str) {
        self.combinatorial.remove(name);
    }
}

impl BuilderInterface for BuilderCollector {
    fn add_combinatorial(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        if self.registered.contains_key(name) {
            return Err(BuilderError::new(format!(
                "name used for a registered and a combinatorial signal: {name}"
            )));
        }
        expression.traverse(&mut self.vars);
        self.outputs.push(name.to_string());
        self.combinatorial.insert(name.to_string(), expression);
        Ok(self)
    }

    fn add_sequential(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        if self.combinatorial.contains_key(name) {
            return Err(BuilderError::new(format!(
                "name used for a registered and a combinatorial signal: {name}"
            )));
        }
        expression.traverse(&mut self.vars);
        self.outputs.push(name.to_string());
        self.registered.insert(name.to_string(), expression);
        Ok(self)
    }
}

/// GAL collector that removes Moore-machine output aliases
/// (`BuilderCollectorGAL`).
#[derive(Clone, Debug)]
pub struct BuilderCollectorGAL {
    inner: BuilderCollector,
    pin_map: PinMap,
    sequential_vars: HashSet<String>,
    double_cell_usage_fixed: bool,
}

impl BuilderCollectorGAL {
    pub fn new(pin_map: PinMap) -> Self {
        BuilderCollectorGAL {
            inner: BuilderCollector::new(),
            pin_map,
            sequential_vars: HashSet::new(),
            double_cell_usage_fixed: false,
        }
    }

    fn check_open(&self) -> Result<(), BuilderError> {
        if self.double_cell_usage_fixed {
            Err(BuilderError::new("wrong BuilderCollectorGAL usage!"))
        } else {
            Ok(())
        }
    }

    fn fix_double_cell_usage(&mut self) {
        if self.double_cell_usage_fixed {
            return;
        }
        let keys: Vec<String> = self.inner.combinatorial.keys().cloned().collect();
        for key in keys {
            let expr = self.inner.combinatorial.get(&key).cloned().unwrap();
            if self
                .pin_map
                .is_simple_alias(&key, &expr, Some(&self.sequential_vars))
            {
                self.inner.remove_output(&key);
                self.inner.remove_combinatorial(&key);
            }
        }
        self.double_cell_usage_fixed = true;
    }

    pub fn outputs(&mut self) -> &[String] {
        self.fix_double_cell_usage();
        self.inner.outputs()
    }

    pub fn inputs(&mut self) -> Vec<String> {
        self.fix_double_cell_usage();
        self.inner.inputs()
    }

    pub fn combinatorial(&mut self) -> &BTreeMap<String, Expression> {
        self.fix_double_cell_usage();
        self.inner.combinatorial()
    }

    pub fn registered(&mut self) -> &BTreeMap<String, Expression> {
        self.fix_double_cell_usage();
        self.inner.registered()
    }
}

impl BuilderInterface for BuilderCollectorGAL {
    fn add_combinatorial(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        self.check_open()?;
        self.inner.add_combinatorial(name, expression)?;
        Ok(self)
    }

    fn add_sequential(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        self.check_open()?;
        self.sequential_vars.insert(name.to_string());
        self.inner.add_sequential(name, expression)?;
        Ok(self)
    }
}

struct CleanVars<'a> {
    cleaner: &'a mut NameCleaner,
}

impl ExpressionModifier for CleanVars<'_> {
    fn modify(&mut self, expression: Expression) -> Expression {
        match expression {
            Expression::Variable(name) => Expression::Variable(self.cleaner.check_name(&name)),
            other => other,
        }
    }
}

/// Builder that cleans names to `[A-Za-z0-9_]` (`CleanNameBuilder`).
pub struct CleanNameBuilder<B: BuilderInterface = BuilderCollector> {
    parent: Option<B>,
    cleaner: Rc<RefCell<NameCleaner>>,
}

impl<B: BuilderInterface> CleanNameBuilder<B> {
    pub fn new(parent: Option<B>) -> Self {
        CleanNameBuilder {
            parent,
            cleaner: Rc::new(RefCell::new(NameCleaner::default())),
        }
    }

    pub fn set_parent(&mut self, parent: B) {
        self.parent = Some(parent);
    }

    pub fn parent(&self) -> Option<&B> {
        self.parent.as_ref()
    }

    pub fn parent_mut(&mut self) -> Option<&mut B> {
        self.parent.as_mut()
    }

    pub fn check_name(&mut self, name: &str) -> String {
        self.cleaner.borrow_mut().check_name(name)
    }

    fn check_expression(&mut self, expression: Expression) -> Expression {
        let mut cleaner = self.cleaner.borrow_mut();
        let mut modifier = CleanVars {
            cleaner: &mut cleaner,
        };
        modify_expression(expression, &mut modifier)
    }

    pub fn create_pin_map(&self) -> PinMap {
        PinMap::with_rename(self.cleaner.clone())
    }
}

impl<B: BuilderInterface> BuilderInterface for CleanNameBuilder<B> {
    fn add_combinatorial(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        let name = self.check_name(name);
        let expression = self.check_expression(expression);
        match self.parent.as_mut() {
            Some(p) => {
                p.add_combinatorial(&name, expression)?;
                Ok(self)
            }
            None => Err(BuilderError::new("CleanNameBuilder has no parent")),
        }
    }

    fn add_sequential(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        let name = self.check_name(name);
        let expression = self.check_expression(expression);
        match self.parent.as_mut() {
            Some(p) => {
                p.add_sequential(&name, expression)?;
                Ok(self)
            }
            None => Err(BuilderError::new("CleanNameBuilder has no parent")),
        }
    }
}
