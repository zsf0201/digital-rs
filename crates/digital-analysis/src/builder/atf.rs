//! ATF150x devices, CUPL/CHN helpers and TT2 exporter
//! (`builder/ATF150x/*`, `builder/tt2/TT2Exporter.java`).

use super::collector::{BuilderCollector, CleanNameBuilder};
use super::cupl::ATF150xCuplExporter;
use super::pinmap::PinMap;
use crate::error::{BuilderError, FuseMapError, PinMapError};
use crate::expression::Expression;
use std::collections::{BTreeMap, HashMap};

fn err(e: impl ToString) -> BuilderError {
    BuilderError::new(e.to_string())
}

type ProductTerms = (Vec<String>, Vec<String>, BTreeMap<StateSet, StateSet>);

/// Pin list builder (`builder/ATF150x/PL.java`).
#[derive(Clone, Debug, Default)]
pub struct PL {
    pin_list: Vec<i32>,
}

impl PL {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn p(&mut self, pins: &[i32]) -> &mut Self {
        self.pin_list.extend_from_slice(pins);
        self
    }

    pub fn e(&mut self, pins: &[i32]) -> &mut Self {
        for &j in pins {
            if let Some(pos) = self.pin_list.iter().position(|&x| x == j) {
                self.pin_list.remove(pos);
            }
        }
        self
    }

    pub fn pi(&mut self, from: i32, to: i32) -> &mut Self {
        for i in from..=to {
            self.pin_list.push(i);
        }
        self
    }

    pub fn pins(&self) -> Vec<i32> {
        self.pin_list.clone()
    }
}

/// Supported ATF150x devices and packages (`ATFDevice`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ATFDevice {
    ATF1502PLCC44,
    ATF1502TQFP44,
    ATF1504PLCC44,
    ATF1504TQFP44,
    ATF1504PLCC84,
    ATF1504TQFP100,
    ATF1508PLCC84,
    ATF1508PQFP100,
    ATF1508TQFP100,
    ATF1508PQFP160,
}

impl ATFDevice {
    pub fn all() -> &'static [ATFDevice] {
        &[
            ATFDevice::ATF1502PLCC44,
            ATFDevice::ATF1502TQFP44,
            ATFDevice::ATF1504PLCC44,
            ATFDevice::ATF1504TQFP44,
            ATFDevice::ATF1504PLCC84,
            ATFDevice::ATF1504TQFP100,
            ATFDevice::ATF1508PLCC84,
            ATFDevice::ATF1508PQFP100,
            ATFDevice::ATF1508TQFP100,
            ATFDevice::ATF1508PQFP160,
        ]
    }

    pub fn device_number(self) -> i32 {
        match self {
            ATFDevice::ATF1502PLCC44 | ATFDevice::ATF1502TQFP44 => 1502,
            ATFDevice::ATF1504PLCC44
            | ATFDevice::ATF1504TQFP44
            | ATFDevice::ATF1504PLCC84
            | ATFDevice::ATF1504TQFP100 => 1504,
            ATFDevice::ATF1508PLCC84
            | ATFDevice::ATF1508PQFP100
            | ATFDevice::ATF1508TQFP100
            | ATFDevice::ATF1508PQFP160 => 1508,
        }
    }

    pub fn clock_pin(self) -> i32 {
        match self {
            ATFDevice::ATF1502PLCC44 | ATFDevice::ATF1504PLCC44 => 43,
            ATFDevice::ATF1502TQFP44 | ATFDevice::ATF1504TQFP44 => 37,
            ATFDevice::ATF1504PLCC84 => 83,
            ATFDevice::ATF1504TQFP100 | ATFDevice::ATF1508TQFP100 => 87,
            ATFDevice::ATF1508PLCC84 => 81,
            ATFDevice::ATF1508PQFP100 => 89,
            ATFDevice::ATF1508PQFP160 => 139,
        }
    }

    pub fn ic_package(self) -> &'static str {
        match self {
            ATFDevice::ATF1502PLCC44 | ATFDevice::ATF1504PLCC44 => "plcc44",
            ATFDevice::ATF1502TQFP44 | ATFDevice::ATF1504TQFP44 => "t44",
            ATFDevice::ATF1504PLCC84 | ATFDevice::ATF1508PLCC84 => "plcc84",
            ATFDevice::ATF1504TQFP100 | ATFDevice::ATF1508TQFP100 => "t100",
            ATFDevice::ATF1508PQFP100 => "q100",
            ATFDevice::ATF1508PQFP160 => "q160",
        }
    }

    pub fn package_name(self) -> &'static str {
        match self {
            ATFDevice::ATF1502PLCC44 | ATFDevice::ATF1504PLCC44 => "plcc44",
            ATFDevice::ATF1502TQFP44 | ATFDevice::ATF1504TQFP44 => "tqfp44",
            ATFDevice::ATF1504PLCC84 | ATFDevice::ATF1508PLCC84 => "plcc84",
            ATFDevice::ATF1504TQFP100 | ATFDevice::ATF1508TQFP100 => "tqfp100",
            ATFDevice::ATF1508PQFP100 => "pqfp100",
            ATFDevice::ATF1508PQFP160 => "pqfp160",
        }
    }

    pub fn pins(self) -> Vec<i32> {
        match self {
            ATFDevice::ATF1502PLCC44 | ATFDevice::ATF1504PLCC44 => vec![
                1, 2, 4, 5, 6, 8, 9, 11, 12, 14, 16, 17, 18, 19, 20, 21, 24, 25, 26, 27, 28, 29,
                31, 33, 34, 36, 37, 38, 39, 40, 41, 43, 44,
            ],
            ATFDevice::ATF1502TQFP44 | ATFDevice::ATF1504TQFP44 => vec![
                2, 3, 5, 6, 8, 10, 11, 12, 13, 14, 15, 18, 19, 20, 21, 22, 23, 25, 27, 28, 30, 31,
                33, 34, 35, 37, 38, 39, 40, 42, 43, 44,
            ],
            ATFDevice::ATF1504PLCC84 => PL::new()
                .pi(1, 84)
                .e(&[14, 23, 62, 71])
                .e(&[7, 19, 32, 42, 47, 59, 72, 82])
                .e(&[3, 43])
                .e(&[13, 26, 38, 53, 66, 78])
                .pins(),
            ATFDevice::ATF1504TQFP100 => PL::new()
                .pi(1, 100)
                .e(&[4, 15, 62, 73])
                .e(&[11, 26, 38, 43, 59, 74, 86, 95])
                .e(&[39, 91])
                .e(&[3, 18, 34, 51, 66, 82])
                .e(&[1, 2, 5, 7, 22, 24, 27, 28, 49, 50, 53, 55, 70, 72, 77, 78])
                .pins(),
            ATFDevice::ATF1508PLCC84 => vec![
                4, 5, 6, 8, 9, 10, 11, 12, 15, 16, 17, 18, 20, 21, 22, 24, 25, 27, 28, 29, 30, 31,
                33, 34, 35, 36, 37, 39, 40, 41, 44, 45, 46, 48, 49, 50, 51, 52, 54, 55, 56, 57, 58,
                60, 61, 63, 64, 65, 67, 68, 69, 70, 73, 74, 75, 76, 77, 79, 80,
            ],
            ATFDevice::ATF1508PQFP100 => PL::new()
                .pi(1, 100)
                .e(&[6, 17, 64, 75])
                .e(&[13, 28, 40, 45, 61, 76, 88, 97])
                .e(&[41, 93])
                .e(&[5, 20, 36, 53, 68, 84])
                .pins(),
            ATFDevice::ATF1508TQFP100 => PL::new()
                .pi(1, 100)
                .e(&[4, 15, 62, 73])
                .e(&[11, 26, 38, 43, 59, 74, 86, 95])
                .e(&[39, 91])
                .e(&[3, 18, 34, 51, 66, 82])
                .pins(),
            ATFDevice::ATF1508PQFP160 => PL::new()
                .pi(1, 160)
                .e(&[9, 22, 99, 112])
                .e(&[17, 42, 60, 66, 95, 113, 138, 148])
                .e(&[61, 143])
                .e(&[8, 26, 55, 79, 104, 133])
                .e(&[
                    1, 2, 3, 4, 5, 6, 7, 34, 35, 36, 37, 38, 39, 40, 44, 45, 46, 47, 74, 75, 76,
                    77, 81, 82, 83, 84, 85, 86, 87, 114, 115, 116, 117, 118, 119, 120, 124, 125,
                    126, 127, 154, 155, 156, 157,
                ])
                .pins(),
        }
    }

    pub fn tt2_dev_name(self) -> String {
        format!("f{}isp{}", self.device_number(), self.ic_package())
    }

    pub fn menu_name(self) -> String {
        format!(
            "ATF{}/{}",
            self.device_number(),
            self.package_name().to_uppercase()
        )
    }

    pub fn cupl_exporter(self, username: &str, date: Option<&str>) -> ATF150xCuplExporter {
        ATF150xCuplExporter::new(
            username,
            date,
            &self.tt2_dev_name(),
            self.clock_pin(),
            &self.pins(),
        )
    }

    pub fn tt2_exporter(self, project_name: &str) -> TT2Exporter {
        let mut tt2 = TT2Exporter::new(project_name);
        tt2.pin_mapping()
            .set_clock_pin(self.clock_pin())
            .set_avail_bidirectional(&self.pins());
        tt2.set_device(&self.tt2_dev_name());
        tt2
    }

    pub fn create_chn(self, jed_path: &str) -> String {
        create_chn(&format!("ATF{}AS", self.device_number()), jed_path)
    }
}

/// Creates the ATMISP `.chn` file content (`CreateCHN`).
pub fn create_chn(device: &str, jed_path: &str) -> String {
    format!("1 4 1 0 \r\n\r\n{device}\r\n10\r\n1\r\n{jed_path}\r\n")
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct StateSet {
    state: Vec<u8>,
}

impl StateSet {
    fn new(len: usize) -> Self {
        StateSet {
            state: vec![0; len],
        }
    }

    fn new_unused(len: usize) -> Self {
        StateSet {
            state: vec![2; len],
        }
    }

    fn set(&mut self, i: usize, value: u8) {
        if i < self.state.len() {
            self.state[i] = value;
        }
    }

    fn set_one(&mut self, i: usize) {
        self.set(i, 1);
    }

    fn to_java_string(&self) -> String {
        self.state
            .iter()
            .map(|&v| match v {
                0 => '0',
                1 => '1',
                _ => '-',
            })
            .collect()
    }
}

/// Exporter for the TT2 format (`builder/tt2/TT2Exporter.java`).
pub struct TT2Exporter {
    clean_name_builder: CleanNameBuilder<BuilderCollector>,
    pin_map: PinMap,
    project_name: String,
    device: String,
}

impl TT2Exporter {
    pub fn new(project_name: &str) -> Self {
        let builder = BuilderCollector::new();
        let clean_name_builder = CleanNameBuilder::new(Some(builder));
        let mut pin_map = clean_name_builder.create_pin_map();
        pin_map.set_clock_pin(43);
        TT2Exporter {
            clean_name_builder,
            pin_map,
            project_name: project_name.to_string(),
            device: "f1502ispplcc44".to_string(),
        }
    }

    pub fn builder(&mut self) -> &mut CleanNameBuilder<BuilderCollector> {
        &mut self.clean_name_builder
    }

    pub fn pin_mapping(&mut self) -> &mut PinMap {
        &mut self.pin_map
    }

    pub fn set_device(&mut self, device: &str) -> &mut Self {
        self.device = device.to_string();
        self
    }

    pub fn check_name(name: &str) -> Result<(), FuseMapError> {
        if name.is_empty() {
            return Err(FuseMapError::new(format!(
                "The name \"{name}\" is not allowed!"
            )));
        }
        let first = name.as_bytes()[0];
        if first.is_ascii_digit() {
            return Err(FuseMapError::new(format!(
                "The name \"{name}\" is not allowed!"
            )));
        }
        for c in name.chars() {
            if !(c.is_ascii_alphanumeric() || c == '_') {
                return Err(FuseMapError::new(format!(
                    "The name \"{name}\" is not allowed!"
                )));
            }
        }
        Ok(())
    }

    pub fn write_to_string(&mut self) -> Result<String, BuilderError> {
        let (inputs, outputs, term_map) = self.create_product_terms()?;
        let mut out = String::new();
        push_line(&mut out, "#$ TOOL CUPL");
        push_line(&mut out, "# Berkeley PLA format generated using Digital");
        push_line(&mut out, &format!("#$ TITLE  {}", self.project_name));
        push_line(&mut out, &format!("#$ DEVICE  {}", self.device));
        self.assign_pins_and_nodes(&mut out)?;
        push_line(&mut out, &format!(".i {}", inputs.len()));
        push_line(&mut out, &format!(".o {}", outputs.len()));
        push_line(&mut out, ".type f");
        if !inputs.is_empty() {
            push_line(&mut out, &format!(".ilb {}", inputs.join(" ")));
        }
        push_line(&mut out, &format!(".ob {}", outputs.join(" ")));
        push_line(&mut out, &format!(".phase {}", "1".repeat(outputs.len())));
        push_line(&mut out, &format!(".p {}", term_map.len()));
        for (k, v) in &term_map {
            push_line(
                &mut out,
                &format!("{} {}", k.to_java_string(), v.to_java_string()),
            );
        }
        push_line(&mut out, ".e");
        Ok(out)
    }

    fn create_product_terms(&mut self) -> Result<ProductTerms, BuilderError> {
        let builder = self
            .clean_name_builder
            .parent()
            .ok_or_else(|| BuilderError::new("TT2Exporter has no builder"))?;
        let mut inputs = builder.inputs();
        let mut var_index_map: HashMap<String, usize> = HashMap::new();
        for (i, name) in inputs.iter().enumerate() {
            Self::check_name(name).map_err(|e| err(e.message))?;
            var_index_map.insert(name.clone(), i);
        }

        let registered = builder.registered().clone();
        let combinatorial = builder.combinatorial().clone();
        let builder_outputs = builder.outputs().to_vec();

        let mut clk_in: Option<StateSet> = None;
        if !registered.is_empty() {
            let clk = inputs.len();
            inputs.push("CLK".to_string());
            var_index_map.insert("CLK".to_string(), clk);
            for reg in registered.keys() {
                let idx = inputs.len();
                inputs.push(format!("{reg}.Q"));
                var_index_map.insert(reg.clone(), idx);
            }
            let mut ci = StateSet::new_unused(inputs.len());
            ci.set(clk, 1);
            clk_in = Some(ci);
        }

        let mut outputs: Vec<String> = Vec::new();
        let mut out_index_map: HashMap<String, usize> = HashMap::new();
        let mut clk_in_list: Vec<usize> = Vec::new();
        for name in &builder_outputs {
            Self::check_name(name).map_err(|e| err(e.message))?;
            if registered.contains_key(name) {
                let idx = outputs.len();
                out_index_map.insert(format!("{name}.REG"), idx);
                outputs.push(format!("{name}.REG"));
                let idx = outputs.len();
                out_index_map.insert(format!("{name}.AR"), idx);
                outputs.push(format!("{name}.AR"));
                clk_in_list.push(outputs.len());
                let idx = outputs.len();
                out_index_map.insert(format!("{name}.C"), idx);
                outputs.push(format!("{name}.C"));
            } else {
                let idx = outputs.len();
                out_index_map.insert(name.clone(), idx);
                outputs.push(name.clone());
            }
        }

        let mut term_map: BTreeMap<StateSet, StateSet> = BTreeMap::new();
        let mut constants_used = false;
        if !registered.is_empty() {
            let mut clk = StateSet::new(outputs.len());
            for &c in &clk_in_list {
                clk.set(c, 1);
            }
            term_map.insert(clk_in.unwrap(), clk);
            constants_used = true;
        }

        let mut constants = StateSet::new(outputs.len());
        let const_prod_input = StateSet::new_unused(inputs.len());

        for (name, expr) in &combinatorial {
            self.add_expression(
                name,
                expr,
                &var_index_map,
                &out_index_map,
                &mut term_map,
                &mut constants,
                &mut constants_used,
            )?;
        }
        for (name, expr) in &registered {
            self.add_expression(
                &format!("{name}.REG"),
                expr,
                &var_index_map,
                &out_index_map,
                &mut term_map,
                &mut constants,
                &mut constants_used,
            )?;
        }

        if constants_used {
            term_map.insert(const_prod_input, constants);
        } else {
            term_map.remove(&const_prod_input);
        }

        Ok((inputs, outputs, term_map))
    }

    #[allow(clippy::too_many_arguments)]
    fn add_expression(
        &self,
        name: &str,
        expression: &Expression,
        var_index_map: &HashMap<String, usize>,
        out_index_map: &HashMap<String, usize>,
        term_map: &mut BTreeMap<StateSet, StateSet>,
        constants: &mut StateSet,
        constants_used: &mut bool,
    ) -> Result<(), BuilderError> {
        match expression {
            Expression::Or(es) => {
                for e in es {
                    self.add_prod_for(name, e, var_index_map, out_index_map, term_map)?;
                }
            }
            Expression::Constant(v) => {
                *constants_used = true;
                if *v {
                    let out_num = out_index_map
                        .get(name)
                        .copied()
                        .ok_or_else(|| BuilderError::new(format!("output {name} not found!")))?;
                    constants.set_one(out_num);
                }
            }
            other => {
                self.add_prod_for(name, other, var_index_map, out_index_map, term_map)?;
            }
        }
        Ok(())
    }

    fn add_prod_for(
        &self,
        name: &str,
        e: &Expression,
        var_index_map: &HashMap<String, usize>,
        out_index_map: &HashMap<String, usize>,
        term_map: &mut BTreeMap<StateSet, StateSet>,
    ) -> Result<(), BuilderError> {
        let mut pt = StateSet::new_unused(var_index_map.len());
        match e {
            Expression::And(es) => {
                for z in es {
                    add_to_prod_input(&mut pt, z, var_index_map)?;
                }
            }
            other => add_to_prod_input(&mut pt, other, var_index_map)?,
        }
        let out_num = out_index_map
            .get(name)
            .copied()
            .ok_or_else(|| BuilderError::new(format!("output {name} not found!")))?;
        let o = term_map
            .entry(pt)
            .or_insert_with(|| StateSet::new(out_index_map.len()));
        o.set_one(out_num);
        Ok(())
    }

    fn assign_pins_and_nodes(&mut self, out: &mut String) -> Result<(), BuilderError> {
        let builder = self
            .clean_name_builder
            .parent()
            .ok_or_else(|| BuilderError::new("TT2Exporter has no builder"))?;
        let inputs = builder.inputs();
        let outputs = builder.outputs().to_vec();
        let registered_empty = builder.registered().is_empty();

        let mut pin_num = 0usize;
        let mut pin = String::new();
        let mut node_num = 0usize;
        let mut node = String::new();

        for i in &inputs {
            let p = self
                .pin_map
                .get_input_for(i)
                .map_err(|e: PinMapError| err(e.message))?;
            pin.push_str(&format!(" {i}+:{p}"));
            pin_num += 1;
        }
        if !registered_empty {
            pin.push_str(&format!(" CLK+:{}", self.pin_map.get_clock_pin()));
            pin_num += 1;
        }
        for o in &outputs {
            let p = self
                .pin_map
                .is_output_assigned(o)
                .map_err(|e: PinMapError| err(e.message))?;
            if p >= 0 {
                pin.push_str(&format!(" {o}+:{p}"));
                pin_num += 1;
            } else {
                node.push_str(&format!(" {o}"));
                node_num += 1;
            }
        }
        if pin_num > 0 {
            out.push_str(&format!("#$ PINS {pin_num}{pin}\r\n"));
        }
        if node_num > 0 {
            out.push_str(&format!("#$ NODES {node_num}{node}\r\n"));
        }
        Ok(())
    }
}

fn push_line(out: &mut String, s: &str) {
    out.push_str(s);
    out.push_str("\r\n");
}

fn add_to_prod_input(
    pt: &mut StateSet,
    z: &Expression,
    var_index_map: &HashMap<String, usize>,
) -> Result<(), BuilderError> {
    match z {
        Expression::Not { expr, .. } => add_var_to_prod_input(pt, expr, true, var_index_map),
        other => add_var_to_prod_input(pt, other, false, var_index_map),
    }
}

fn add_var_to_prod_input(
    pt: &mut StateSet,
    var: &Expression,
    invers: bool,
    var_index_map: &HashMap<String, usize>,
) -> Result<(), BuilderError> {
    match var {
        Expression::Variable(name) => {
            let idx = var_index_map
                .get(name)
                .copied()
                .ok_or_else(|| BuilderError::new(format!("ident {name} not found!")))?;
            pt.set(idx, if invers { 0 } else { 1 });
            Ok(())
        }
        Expression::Constant(_) => Err(BuilderError::new(
            "It is not possible to set physical pins to constant values!",
        )),
        _ => Err(BuilderError::new("invalid expression")),
    }
}
