//! GAL16v8 / GAL22v10 JEDEC exporters (`builder/Gal16v8/Gal16v8JEDECExporter.java`,
//! `builder/Gal22v10/Gal22v10JEDECExporter.java`).

use super::collector::BuilderCollectorGAL;
use super::jedec::{FuseMap, FuseMapFiller, JedecWriter};
use super::pinmap::PinMap;
use crate::error::{BuilderError, FuseMapError, PinMapError};

fn err(e: impl ToString) -> BuilderError {
    BuilderError::new(e.to_string())
}

/// Lattice GAL16v8 JEDEC exporter.
pub struct Gal16v8JedecExporter {
    map: FuseMap,
    builder: BuilderCollectorGAL,
    pin_map: PinMap,
}

impl Default for Gal16v8JedecExporter {
    fn default() -> Self {
        Self::new()
    }
}

impl Gal16v8JedecExporter {
    const SYN: usize = 2192;
    const AC0: usize = 2193;
    const PTD_START: usize = 2128;
    const PTD_END: usize = 2191;
    const XOR: usize = 2048;
    const AC1: usize = 2120;

    pub fn new() -> Self {
        let mut map = FuseMap::new(2194);
        for i in Self::PTD_START..=Self::PTD_END {
            map.set_fuse(i, true);
        }
        let mut pin_map = PinMap::new();
        pin_map
            .set_avail_inputs(&[2, 3, 4, 5, 6, 7, 8, 9])
            .set_avail_outputs(&[12, 13, 14, 15, 16, 17, 18, 19]);
        let builder = BuilderCollectorGAL::new(pin_map.clone());
        Gal16v8JedecExporter {
            map,
            builder,
            pin_map,
        }
    }

    pub fn builder(&mut self) -> &mut BuilderCollectorGAL {
        &mut self.builder
    }

    pub fn pin_mapping(&mut self) -> &mut PinMap {
        &mut self.pin_map
    }

    fn init(&mut self, registered: bool) {
        if registered {
            self.map.set_fuse(Self::SYN, false);
            self.map.set_fuse(Self::AC0, true);
        } else {
            self.map.set_fuse(Self::SYN, true);
            self.map.set_fuse(Self::AC0, false);
        }
        for i in 0..8 {
            self.map.set_fuse(Self::AC1 + i, true);
        }
    }

    pub fn write_to_bytes(&mut self) -> Result<Vec<u8>, BuilderError> {
        let registered = !self.builder.registered().is_empty();
        self.init(registered);

        let inputs = self.builder.inputs();
        let outputs = self.builder.outputs().to_vec();
        let combinatorial = self.builder.combinatorial().clone();
        let registered_map = self.builder.registered().clone();

        let mut input_pins = Vec::with_capacity(inputs.len());
        for input in &inputs {
            let i = self
                .pin_map
                .get_input_for(input)
                .map_err(|e: PinMapError| err(e.message))?
                - 2;
            input_pins.push((input.clone(), i));
        }
        let mut output_pins = Vec::with_capacity(outputs.len());
        for o in &outputs {
            let i = 19
                - self
                    .pin_map
                    .get_output_for(o)
                    .map_err(|e: PinMapError| err(e.message))?;
            output_pins.push((o.clone(), i));
        }

        for (o, olmc) in &output_pins {
            let offs = (*olmc * 256) as usize;
            self.map.set_fuse(Self::XOR + *olmc as usize, true);
            if combinatorial.contains_key(o) {
                if registered {
                    for j in 0..32 {
                        self.map.set_fuse(offs + j, true);
                    }
                } else {
                    self.map.set_fuse(Self::AC1 + *olmc as usize, false);
                }
            } else if registered_map.contains_key(o) {
                self.map.set_fuse(Self::AC1 + *olmc as usize, false);
            } else {
                return Err(err(format!("variable {o} not found!")));
            }
        }

        {
            let mut filler = FuseMapFiller::new(&mut self.map, 16);
            for (input, i) in &input_pins {
                filler.add_variable((i * 2) as usize, input);
            }
            for (o, i) in &output_pins {
                filler.add_variable((i * 2 + 1) as usize, o);
            }
            for (o, olmc) in &output_pins {
                let offs = (*olmc * 256) as usize;
                if let Some(expr) = combinatorial.get(o) {
                    if registered {
                        filler
                            .fill_expression(offs + 32, expr, 7)
                            .map_err(|e: FuseMapError| err(e.message))?;
                    } else {
                        filler
                            .fill_expression(offs, expr, 8)
                            .map_err(|e: FuseMapError| err(e.message))?;
                    }
                } else if let Some(expr) = registered_map.get(o) {
                    filler
                        .fill_expression(offs, expr, 8)
                        .map_err(|e: FuseMapError| err(e.message))?;
                }
            }
        }

        let mut w = JedecWriter::new();
        w.println("Digital GAL16v8 assembler*");
        w.write_fuse_map(&self.map);
        Ok(w.finish())
    }

    pub fn write_to_string(&mut self) -> Result<String, BuilderError> {
        Ok(self.write_to_bytes()?.into_iter().map(char::from).collect())
    }
}

/// Lattice GAL22v10 JEDEC exporter.
pub struct Gal22v10JedecExporter {
    map: FuseMap,
    builder: BuilderCollectorGAL,
    pin_map: PinMap,
}

impl Default for Gal22v10JedecExporter {
    fn default() -> Self {
        Self::new()
    }
}

impl Gal22v10JedecExporter {
    const PRODUCTS_BY_OLMC: [usize; 10] = [8, 10, 12, 14, 16, 16, 14, 12, 10, 8];
    const OE_FUSE_NUM_BY_OLMC: [usize; 10] =
        [44, 440, 924, 1496, 2156, 2904, 3652, 4312, 4884, 5368];
    const S0: usize = 5808;
    const S1: usize = 5809;

    pub fn new() -> Self {
        let map = FuseMap::new(5892);
        let mut pin_map = PinMap::new();
        pin_map
            .set_avail_inputs(&[2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 13])
            .set_avail_outputs(&[14, 15, 16, 17, 18, 19, 20, 21, 22, 23]);
        let builder = BuilderCollectorGAL::new(pin_map.clone());
        Gal22v10JedecExporter {
            map,
            builder,
            pin_map,
        }
    }

    pub fn builder(&mut self) -> &mut BuilderCollectorGAL {
        &mut self.builder
    }

    pub fn pin_mapping(&mut self) -> &mut PinMap {
        &mut self.pin_map
    }

    pub fn write_to_bytes(&mut self) -> Result<Vec<u8>, BuilderError> {
        let inputs = self.builder.inputs();
        let outputs = self.builder.outputs().to_vec();
        let combinatorial = self.builder.combinatorial().clone();
        let registered_map = self.builder.registered().clone();

        let mut input_pins = Vec::with_capacity(inputs.len());
        for input in &inputs {
            let i = self
                .pin_map
                .get_input_for(input)
                .map_err(|e: PinMapError| err(e.message))?;
            input_pins.push((input.clone(), i));
        }
        let mut output_pins = Vec::with_capacity(outputs.len());
        for o in &outputs {
            let i = 23
                - self
                    .pin_map
                    .get_output_for(o)
                    .map_err(|e: PinMapError| err(e.message))?;
            output_pins.push((o.clone(), i));
        }

        for (o, olmc) in &output_pins {
            let offs = Self::OE_FUSE_NUM_BY_OLMC[*olmc as usize];
            for j in 0..44 {
                self.map.set_fuse(offs + j, true);
            }
            self.map.set_fuse(Self::S0 + *olmc as usize * 2, true);
            if combinatorial.contains_key(o) {
                self.map.set_fuse(Self::S1 + *olmc as usize * 2, true);
            } else if !registered_map.contains_key(o) {
                return Err(err(format!("variable {o} not found!")));
            }
        }

        {
            let mut filler = FuseMapFiller::new(&mut self.map, 22);
            for (input, i) in &input_pins {
                if *i == 13 {
                    filler.add_variable(21, input);
                } else {
                    filler.add_variable(((*i - 1) * 2) as usize, input);
                }
            }
            for (o, i) in &output_pins {
                filler.add_variable_reverse((*i * 2 + 1) as usize, o);
            }
            for (o, olmc) in &output_pins {
                let offs = Self::OE_FUSE_NUM_BY_OLMC[*olmc as usize];
                let products = Self::PRODUCTS_BY_OLMC[*olmc as usize];
                if let Some(expr) = combinatorial.get(o) {
                    filler
                        .fill_expression(offs + 44, expr, products)
                        .map_err(|e: FuseMapError| err(e.message))?;
                } else if let Some(expr) = registered_map.get(o) {
                    filler
                        .fill_expression(offs + 44, expr, products)
                        .map_err(|e: FuseMapError| err(e.message))?;
                }
            }
        }

        let mut w = JedecWriter::new();
        w.println("Digital GAL22v10 assembler*");
        w.write_fuse_map(&self.map);
        Ok(w.finish())
    }

    pub fn write_to_string(&mut self) -> Result<String, BuilderError> {
        Ok(self.write_to_bytes()?.into_iter().map(char::from).collect())
    }
}
