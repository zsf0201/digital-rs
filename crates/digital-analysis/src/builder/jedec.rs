//! JEDEC fuse map helpers (`builder/jedec/*`).

use crate::error::FuseMapError;
use crate::expression::Expression;
use std::collections::HashMap;

/// Fuse map (`builder/jedec/FuseMap.java`).
#[derive(Clone, Debug)]
pub struct FuseMap {
    fuses: usize,
    fuse_data: Vec<u8>,
}

impl FuseMap {
    pub fn new(fuses: usize) -> Self {
        FuseMap {
            fuses,
            fuse_data: vec![0; fuses.div_ceil(8)],
        }
    }

    pub fn fuses(&self) -> usize {
        self.fuses
    }

    pub fn set_fuse(&mut self, fuse: usize, set: bool) {
        let index = fuse >> 3;
        let n = fuse & 7;
        let mask = 1u8 << n;
        if set {
            self.fuse_data[index] |= mask;
        } else {
            self.fuse_data[index] &= !mask;
        }
    }

    pub fn set_fuse_on(&mut self, fuse: usize) {
        self.set_fuse(fuse, true);
    }

    pub fn get_fuse(&self, fuse: usize) -> bool {
        let index = fuse >> 3;
        let n = fuse & 7;
        let mask = 1u8 << n;
        (self.fuse_data[index] & mask) != 0
    }

    pub fn jedec_checksum(&self) -> u32 {
        let mut c: u32 = 0;
        for &b in &self.fuse_data {
            c += u32::from(b);
        }
        c & 0xffff
    }

    pub fn fuse_data(&self) -> &[u8] {
        &self.fuse_data
    }
}

#[derive(Clone, Copy, Debug)]
struct MapEntry {
    index: usize,
    swap: bool,
}

impl MapEntry {
    fn get_fuse(&self, invert: bool) -> usize {
        let mut fuse = self.index * 2;
        if self.swap {
            if !invert {
                fuse += 1;
            }
        } else if invert {
            fuse += 1;
        }
        fuse
    }
}

/// Fills product terms into a fuse map (`builder/jedec/FuseMapFiller.java`).
pub struct FuseMapFiller<'a> {
    fuse_map: &'a mut FuseMap,
    vars_connected_to_map: usize,
    var_map: HashMap<String, MapEntry>,
}

impl<'a> FuseMapFiller<'a> {
    pub fn new(fuse_map: &'a mut FuseMap, vars_connected_to_map: usize) -> Self {
        FuseMapFiller {
            fuse_map,
            vars_connected_to_map,
            var_map: HashMap::new(),
        }
    }

    pub fn add_variable(&mut self, index: usize, var: &str) -> &mut Self {
        self.var_map
            .insert(var.to_string(), MapEntry { index, swap: false });
        self
    }

    pub fn add_variable_reverse(&mut self, index: usize, var: &str) -> &mut Self {
        self.var_map
            .insert(var.to_string(), MapEntry { index, swap: true });
        self
    }

    pub fn fill_expression(
        &mut self,
        mut offs: usize,
        exp: &Expression,
        product_terms: usize,
    ) -> Result<(), FuseMapError> {
        let terms: Vec<&Expression> = match exp {
            Expression::Or(es) => es.iter().collect(),
            other => vec![other],
        };
        if terms.len() > product_terms {
            return Err(FuseMapError::new(format!(
                "only {product_terms} product terms supported but {} needed!",
                terms.len()
            )));
        }
        let fuses_in_term = self.vars_connected_to_map * 2;
        for e in terms {
            for i in 0..fuses_in_term {
                self.fuse_map.set_fuse(offs + i, true);
            }
            let ands: Vec<&Expression> = match e {
                Expression::And(es) => es.iter().collect(),
                other => vec![other],
            };
            for v in ands {
                let (var, invert) = match v {
                    Expression::Variable(name) => (name.as_str(), false),
                    Expression::Not { expr, .. } => match expr.as_ref() {
                        Expression::Variable(name) => (name.as_str(), true),
                        _ => {
                            return Err(FuseMapError::new("NOT does not contain a variable!"));
                        }
                    },
                    _ => {
                        return Err(FuseMapError::new("only VAR or NOT VAR allowed!"));
                    }
                };
                let Some(entry) = self.var_map.get(var) else {
                    return Err(FuseMapError::new(format!(
                        "VAR {var} not found in term list!"
                    )));
                };
                let fuse = entry.get_fuse(invert);
                self.fuse_map.set_fuse(offs + fuse, false);
            }
            offs += fuses_in_term;
        }
        Ok(())
    }
}

/// JEDEC file writer (`builder/jedec/JedecWriter.java`).
#[derive(Clone, Debug)]
pub struct JedecWriter {
    out: Vec<u8>,
    checksum: u32,
}

impl Default for JedecWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl JedecWriter {
    const LINELEN: usize = 32;

    pub fn new() -> Self {
        let mut w = JedecWriter {
            out: Vec::new(),
            checksum: 0,
        };
        w.write_byte(2);
        w
    }

    fn write_byte(&mut self, b: u8) {
        self.out.push(b);
        self.checksum += u32::from(b & 0x7f);
    }

    pub fn print(&mut self, s: &str) -> &mut Self {
        for b in s.bytes() {
            self.write_byte(b);
        }
        self
    }

    pub fn println(&mut self, s: &str) -> &mut Self {
        self.print(s);
        self.print("\r\n");
        self
    }

    pub fn write_fuse_map(&mut self, fuse_map: &FuseMap) -> &mut Self {
        self.println(&format!("QF{}*", fuse_map.fuses()));
        self.println("G0*");
        self.println("F0*");
        let lines = fuse_map.fuses().div_ceil(Self::LINELEN);
        for li in 0..lines {
            let pos = li * Self::LINELEN;
            let len = Self::LINELEN.min(fuse_map.fuses() - pos);
            let mut contains_one = false;
            let mut sb = format!("L{pos} ");
            for i in 0..len {
                if fuse_map.get_fuse(pos + i) {
                    sb.push('1');
                    contains_one = true;
                } else {
                    sb.push('0');
                }
            }
            if contains_one {
                self.print(&sb);
                self.print("*");
                self.print("\r\n");
            }
        }
        self.println(&format!("C{:04X}*", fuse_map.jedec_checksum()));
        self
    }

    pub fn checksum(&self) -> u32 {
        self.checksum
    }

    /// Finishes the file (writes ETX and the checksum) and returns the bytes.
    pub fn finish(mut self) -> Vec<u8> {
        self.write_byte(3);
        let hex = format!("{:04X}", self.checksum & 0xffff);
        for b in hex.bytes() {
            self.out.push(b);
        }
        self.out
    }

    /// Finishes the file and returns it as an ISO-8859-1 string.
    pub fn finish_string(self) -> String {
        self.finish().into_iter().map(char::from).collect()
    }
}
