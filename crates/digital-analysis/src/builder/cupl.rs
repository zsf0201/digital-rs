//! CUPL exporters (`builder/Gal16v8/CuplExporter.java`,
//! `builder/Gal22v10/Gal22v10CuplExporter.java`,
//! `builder/ATF150x/ATF150xCuplExporter.java`).

use super::collector::{BuilderCollectorGAL, BuilderInterface, CleanNameBuilder};
use super::pinmap::PinMap;
use crate::error::{BuilderError, PinMapError};
use crate::expression::format::FormatToExpression;
use crate::expression::{Expression, ExpressionVisitor};

const NOT_ALLOWED_CHARS: &str = " &#()-+[]/:.*;,!'=@$^\"";

const NOT_ALLOWED_WORDS: &[&str] = &[
    "APPEND",
    "FUNCTION",
    "PARTNO",
    "ASSEMBLY",
    "FUSE",
    "PIN",
    "ASSY",
    "GROUP",
    "PINNNODE",
    "COMPANY",
    "IF",
    "PRESENT",
    "CONDITION",
    "JUMP",
    "REV",
    "DATE",
    "LOC",
    "REVISION",
    "DEFAULT",
    "LOCATION",
    "SEQUENCE",
    "DESIGNER",
    "MACRO",
    "SEQUENCED",
    "DEVICE",
    "MIN",
    "SEQUENCEJK",
    "ELSE",
    "NAME",
    "SEQUENCERS",
    "FIELD",
    "NODE",
    "SEQUENCET",
    "FLD",
    "OUT",
    "TABLE",
    "FORMAT",
    "D",
];

struct NotAllowedVariablesVisitor;

impl NotAllowedVariablesVisitor {
    fn check(v: &str) -> Result<(), BuilderError> {
        if v.chars().any(|c| NOT_ALLOWED_CHARS.contains(c)) || NOT_ALLOWED_WORDS.contains(&v) {
            return Err(BuilderError::new(format!(
                "Variable {v} is not allowed in CUPL source!"
            )));
        }
        Ok(())
    }
}

impl ExpressionVisitor for NotAllowedVariablesVisitor {
    fn visit(&mut self, expression: &Expression) -> bool {
        if let Expression::Variable(v) = expression
            && let Err(e) = Self::check(v)
        {
            // The visitor trait cannot return errors; validation is repeated
            // in `validate` below. This keeps traversal cheap.
            let _ = e;
        }
        true
    }
}

fn validate_expression(expression: &Expression) -> Result<(), BuilderError> {
    let mut vars = crate::expression::VariableVisitor::new();
    expression.traverse(&mut vars);
    for v in vars.variables() {
        NotAllowedVariablesVisitor::check(v)?;
    }
    Ok(())
}

/// CUPL builder with variable-name validation.
#[derive(Clone, Debug)]
pub struct CuplBuilder {
    inner: BuilderCollectorGAL,
}

impl CuplBuilder {
    pub fn new(pin_map: PinMap) -> Self {
        CuplBuilder {
            inner: BuilderCollectorGAL::new(pin_map),
        }
    }

    pub fn outputs(&mut self) -> &[String] {
        self.inner.outputs()
    }

    pub fn inputs(&mut self) -> Vec<String> {
        self.inner.inputs()
    }

    pub fn combinatorial(&mut self) -> &std::collections::BTreeMap<String, Expression> {
        self.inner.combinatorial()
    }

    pub fn registered(&mut self) -> &std::collections::BTreeMap<String, Expression> {
        self.inner.registered()
    }
}

impl BuilderInterface for CuplBuilder {
    fn add_combinatorial(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        validate_expression(&expression)?;
        NotAllowedVariablesVisitor::check(name)?;
        self.inner.add_combinatorial(name, expression)?;
        Ok(self)
    }

    fn add_sequential(
        &mut self,
        name: &str,
        expression: Expression,
    ) -> Result<&mut Self, BuilderError> {
        validate_expression(&expression)?;
        NotAllowedVariablesVisitor::check(name)?;
        self.inner.add_sequential(name, expression)?;
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CuplFlavor {
    Gal16v8,
    Gal22v10,
    Atf150x,
}

/// Creates a CUPL source file (`CuplExporter`).
pub struct CuplExporter {
    username: String,
    date: Option<String>,
    builder: CleanNameBuilder<CuplBuilder>,
    pin_map: PinMap,
    dev_name: String,
    project_name: String,
    create_nodes: bool,
    clock_pin: i32,
    flavor: CuplFlavor,
}

impl CuplExporter {
    pub fn new(username: &str, date: Option<&str>) -> Self {
        let mut e = Self::with_device(username, date, "g16v8a", CuplFlavor::Gal16v8);
        e.pin_map
            .set_avail_inputs(&[2, 3, 4, 5, 6, 7, 8, 9])
            .set_avail_outputs(&[12, 13, 14, 15, 16, 17, 18, 19]);
        e
    }

    pub(crate) fn with_device(
        username: &str,
        date: Option<&str>,
        dev_name: &str,
        flavor: CuplFlavor,
    ) -> Self {
        let mut builder = CleanNameBuilder::new(None);
        let pin_map = builder.create_pin_map();
        builder.set_parent(CuplBuilder::new(pin_map.clone()));
        CuplExporter {
            username: username.to_string(),
            date: date.map(|s| s.to_string()),
            builder,
            pin_map,
            dev_name: dev_name.to_string(),
            project_name: String::new(),
            create_nodes: false,
            clock_pin: 1,
            flavor,
        }
    }

    pub fn set_project_name(&mut self, project_name: &str) -> &mut Self {
        self.project_name = project_name.to_string();
        self
    }

    pub fn set_create_nodes(&mut self, create_nodes: bool) {
        self.create_nodes = create_nodes;
    }

    pub(crate) fn set_clock_pin(&mut self, clock_pin: i32) {
        self.clock_pin = clock_pin;
    }

    pub fn builder(&mut self) -> &mut CleanNameBuilder<CuplBuilder> {
        &mut self.builder
    }

    pub fn pin_mapping(&mut self) -> &mut PinMap {
        &mut self.pin_map
    }

    pub fn pin_mapping_ref(&self) -> &PinMap {
        &self.pin_map
    }

    fn format_date(&self) -> &str {
        match &self.date {
            Some(d) => d.as_str(),
            None => "unknownDate",
        }
    }

    fn header_extra(&self) -> &'static str {
        match self.flavor {
            CuplFlavor::Gal16v8 => "",
            CuplFlavor::Gal22v10 => "\r\nar = 'b'0 ;\r\nsp = 'b'0 ;\r\n",
            CuplFlavor::Atf150x => "\r\nar = 'b'0 ;\r\n",
        }
    }

    fn sequential_extra(&self, name: &str) -> String {
        match self.flavor {
            CuplFlavor::Gal16v8 => String::new(),
            CuplFlavor::Gal22v10 => {
                format!("{name}.ar = ar ;\r\n{name}.sp = sp ;\r\n")
            }
            CuplFlavor::Atf150x => {
                format!("{name}.ck = CLK ;\r\n{name}.ar = ar ;\r\n")
            }
        }
    }

    pub fn write_to_string(&mut self) -> Result<String, BuilderError> {
        let mut out = String::new();
        out.push_str(&format!("Name     {} ;\r\n", self.project_name));
        out.push_str("PartNo   00 ;\r\n");
        out.push_str(&format!("Date     {} ;\r\n", self.format_date()));
        out.push_str("Revision 01 ;\r\n");
        out.push_str(&format!("Designer {} ;\r\n", self.username));
        out.push_str("Company  unknown ;\r\n");
        out.push_str("Assembly None ;\r\n");
        out.push_str("Location unknown ;\r\n");
        out.push_str(&format!("Device   {} ;\r\n", self.dev_name));
        out.push_str(self.header_extra());

        let registered_empty = self
            .builder
            .parent_mut()
            .map(|b| b.registered().is_empty())
            .unwrap_or(true);
        let inputs = self
            .builder
            .parent_mut()
            .map(|b| b.inputs())
            .unwrap_or_default();
        let outputs = self
            .builder
            .parent_mut()
            .map(|b| b.outputs().to_vec())
            .unwrap_or_default();
        let registered = self
            .builder
            .parent_mut()
            .map(|b| b.registered().clone())
            .unwrap_or_default();
        let combinatorial = self
            .builder
            .parent_mut()
            .map(|b| b.combinatorial().clone())
            .unwrap_or_default();

        out.push_str("\r\n/* inputs */\r\n");
        if !registered_empty {
            out.push_str(&format!("PIN {} = CLK;\r\n", self.clock_pin));
        }
        for input in &inputs {
            let pin = self
                .pin_map
                .get_input_for(input)
                .map_err(|e: PinMapError| BuilderError::new(e.message))?;
            out.push_str(&format!("PIN {pin} = {input};\r\n"));
        }

        out.push_str("\r\n/* outputs */\r\n");
        for var in &outputs {
            if self.create_nodes {
                let p = self
                    .pin_map
                    .is_output_assigned(var)
                    .map_err(|e: PinMapError| BuilderError::new(e.message))?;
                if p >= 0 {
                    out.push_str(&format!("PIN {p} = {var};\r\n"));
                } else {
                    out.push_str(&format!("NODE {var};\r\n"));
                }
            } else {
                let pin = self
                    .pin_map
                    .get_output_for(var)
                    .map_err(|e: PinMapError| BuilderError::new(e.message))?;
                out.push_str(&format!("PIN {pin} = {var};\r\n"));
            }
        }

        if !registered.is_empty() {
            out.push_str("\r\n/* sequential logic */\r\n");
            for (name, expr) in &registered {
                out.push_str(&format!("{name}.D = "));
                break_lines(&mut out, &FormatToExpression::Cupl.format(expr));
                out.push_str(";\r\n");
                out.push_str(&self.sequential_extra(name));
            }
        }

        if !combinatorial.is_empty() {
            out.push_str("\r\n/* combinatorial logic */\r\n");
            for (name, expr) in &combinatorial {
                out.push_str(&format!("{name} = "));
                break_lines(&mut out, &FormatToExpression::Cupl.format(expr));
                out.push_str(";\r\n");
            }
        }
        Ok(out)
    }
}

fn break_lines(out: &mut String, expression: &str) {
    let mut pos = 0usize;
    for c in expression.chars() {
        if pos > 80 && c == '#' {
            out.push_str("\r\n     ");
            pos = 0;
        }
        out.push(c);
        pos += 1;
    }
}

/// GAL22V10 CUPL exporter (`Gal22v10CuplExporter`).
pub struct Gal22v10CuplExporter {
    inner: CuplExporter,
}

impl Gal22v10CuplExporter {
    pub fn new(username: &str, date: Option<&str>) -> Self {
        let mut inner = CuplExporter::with_device(username, date, "g22v10", CuplFlavor::Gal22v10);
        inner
            .pin_map
            .set_avail_inputs(&[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13])
            .set_avail_outputs(&[14, 15, 16, 17, 18, 19, 20, 21, 22, 23]);
        Gal22v10CuplExporter { inner }
    }

    pub fn set_project_name(&mut self, project_name: &str) -> &mut Self {
        self.inner.set_project_name(project_name);
        self
    }

    pub fn builder(&mut self) -> &mut CleanNameBuilder<CuplBuilder> {
        self.inner.builder()
    }

    pub fn pin_mapping(&mut self) -> &mut PinMap {
        self.inner.pin_mapping()
    }

    pub fn write_to_string(&mut self) -> Result<String, BuilderError> {
        self.inner.write_to_string()
    }
}

/// ATF150x CUPL exporter (`ATF150xCuplExporter`).
pub struct ATF150xCuplExporter {
    inner: CuplExporter,
}

impl ATF150xCuplExporter {
    pub fn new(
        username: &str,
        date: Option<&str>,
        dev_name: &str,
        clock_pin: i32,
        pins: &[i32],
    ) -> Self {
        let mut inner = CuplExporter::with_device(username, date, dev_name, CuplFlavor::Atf150x);
        inner.pin_map.set_avail_bidirectional(pins);
        inner.set_clock_pin(clock_pin);
        inner.set_create_nodes(true);
        ATF150xCuplExporter { inner }
    }

    pub fn set_project_name(&mut self, project_name: &str) -> &mut Self {
        self.inner.set_project_name(project_name);
        self
    }

    pub fn builder(&mut self) -> &mut CleanNameBuilder<CuplBuilder> {
        self.inner.builder()
    }

    pub fn pin_mapping(&mut self) -> &mut PinMap {
        self.inner.pin_mapping()
    }

    pub fn write_to_string(&mut self) -> Result<String, BuilderError> {
        self.inner.write_to_string()
    }
}
