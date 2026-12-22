//! Built-in element behaviours.
//!
//! Each entry transforms the already-resolved input signals and pre-allocated
//! output signals into nodes / model metadata (port of `core/**` classes).

use crate::pins::{in_default, output_bits};
use digital_core::bits::mask;
use digital_core::model::{CoreError, CoreResult, Model, Node, Signal, SignalId, WriteCtx};
use digital_formats::DigElement;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateKind {
    And,
    NAnd,
    Or,
    NOr,
    XOr,
    XNOr,
    Not,
}

pub struct GateNode {
    kind: GateKind,
    inputs: Vec<SignalId>,
    invert: Vec<bool>,
    output: SignalId,
    cached: Vec<u64>,
}

impl GateNode {
    fn calc(&self) -> u64 {
        match self.kind {
            GateKind::Not => !self.cached.first().copied().unwrap_or(0),
            GateKind::And | GateKind::NAnd => {
                let mut f = u64::MAX;
                for &v in &self.cached {
                    f &= v;
                }
                if self.kind == GateKind::NAnd { !f } else { f }
            }
            GateKind::Or | GateKind::NOr => {
                let mut f = 0u64;
                for &v in &self.cached {
                    f |= v;
                }
                if self.kind == GateKind::NOr { !f } else { f }
            }
            GateKind::XOr | GateKind::XNOr => {
                let mut f = 0u64;
                for &v in &self.cached {
                    f ^= v;
                }
                if self.kind == GateKind::XNOr { !f } else { f }
            }
        }
    }
}

impl Node for GateNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.cached.clear();
        for (i, &id) in self.inputs.iter().enumerate() {
            let s = &signals[id];
            let inv = self.invert.get(i).copied().unwrap_or(false);
            let raw = s.get_value();
            let v = if inv {
                // Java InverterConfig: invert value bits, keep high-Z bits.
                let m = s.mask() & !s.high_z();
                (!raw & m) | (raw & s.high_z())
            } else {
                raw
            };
            self.cached.push(v);
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let out = self.calc();
        ctx.set(signals, self.output, out)
    }
}

fn check_bits(sig: &Signal, expected: u32) -> CoreResult<()> {
    if sig.bits != expected {
        return Err(CoreError::new(format!(
            "There are {expected} bits needed, but {} bits found",
            sig.bits
        )));
    }
    Ok(())
}

fn make_gate(
    el: &DigElement,
    kind: GateKind,
    inputs: &[SignalId],
    outputs: &[SignalId],
    model: &mut Model,
) -> CoreResult<()> {
    let bits = el.attributes.bits();
    for &i in inputs {
        check_bits(&model.signals[i], bits)?;
    }
    let invert = if kind == GateKind::Not {
        Vec::new()
    } else {
        let ic = el.attributes.inverter_config();
        let n = inputs.len();
        (1..=n)
            .map(|k| ic.iter().any(|s| s == &format!("In_{k}")))
            .collect()
    };
    let node = GateNode {
        kind,
        inputs: inputs.to_vec(),
        invert,
        output: outputs[0],
        cached: Vec::with_capacity(inputs.len()),
    };
    model.add_node(inputs, Box::new(node));
    Ok(())
}

/// Creates the element's model contribution. `inputs` and `outputs` are
/// ordered by the pin declaration order from [`crate::pins::element_pins`].
pub fn instantiate(
    el: &DigElement,
    inputs: &[SignalId],
    outputs: &[SignalId],
    model: &mut Model,
) -> CoreResult<()> {
    let a = &el.attributes;
    let pin_attr = || {
        let p = a.string("pinNumber");
        if p.trim().is_empty() { None } else { Some(p) }
    };
    match el.element_name.as_str() {
        "And" => make_gate(el, GateKind::And, inputs, outputs, model),
        "NAnd" => make_gate(el, GateKind::NAnd, inputs, outputs, model),
        "Or" => make_gate(el, GateKind::Or, inputs, outputs, model),
        "NOr" => make_gate(el, GateKind::NOr, inputs, outputs, model),
        "XOr" => make_gate(el, GateKind::XOr, inputs, outputs, model),
        "XNOr" => make_gate(el, GateKind::XNOr, inputs, outputs, model),
        "Not" => make_gate(el, GateKind::Not, inputs, outputs, model),
        "In" => {
            let out = outputs[0];
            let label = a.label();
            let bits = a.bits();
            let (def_val, def_z) = in_default(a);
            let is_high_z = a.bool_or("isHighZ", false);
            {
                let s = &mut model.signals[out];
                s.name = "out".into();
                s.bits = bits;
                s.mask = mask(bits);
                if def_z || is_high_z {
                    s.bidirectional = true;
                }
                if def_z {
                    s.high_z = s.mask;
                    s.value = 0;
                } else {
                    s.value = def_val & s.mask;
                    s.high_z = 0;
                }
            }
            model.add_input(out, &label, pin_attr());
            Ok(())
        }
        "Out" | "LED" => {
            let label = a.label();
            if !label.trim().is_empty() {
                model.add_output(inputs[0], &label, pin_attr());
            }
            Ok(())
        }
        "Const" => {
            let out = outputs[0];
            let bits = a.bits();
            // Keys.VALUE defaults to 1 in Digital (not 0); the output is constant.
            let value = a.int_or("Value", 1) as u64;
            let s = &mut model.signals[out];
            s.bits = bits;
            s.mask = mask(bits);
            s.value = value & s.mask;
            s.high_z = 0;
            s.is_constant = true;
            Ok(())
        }
        "Ground" => {
            let out = outputs[0];
            let s = &mut model.signals[out];
            s.value = 0;
            s.high_z = 0;
            Ok(())
        }
        "VDD" => {
            let out = outputs[0];
            let s = &mut model.signals[out];
            s.value = 1;
            s.high_z = 0;
            Ok(())
        }
        "PullUp" | "PullDown" => {
            let out = outputs[0];
            let bits = a.bits();
            let pull = if el.element_name == "PullUp" {
                digital_core::model::Pull::PullUp
            } else {
                digital_core::model::Pull::PullDown
            };
            let s = &mut model.signals[out];
            s.bits = bits;
            s.mask = mask(bits);
            s.value = 0;
            s.high_z = s.mask;
            s.pull = pull;
            Ok(())
        }
        "Clock" => {
            let out = outputs[0];
            let label = a.label();
            let run = a.bool_or("runRealTime", false);
            let freq = if run {
                a.int_or("Frequency", 1).max(1) as u32
            } else {
                0
            };
            model.add_clock(out, &label, pin_attr(), freq, run);
            Ok(())
        }
        "Tunnel" => Ok(()),
        other => Err(CoreError::new(format!(
            "Element not supported yet: {other}"
        ))),
    }
}

/// Sets up an output signal's bit width (helper used by the builder).
pub fn prepare_output_signal(el: &DigElement, pin_name: &str, sig: &mut Signal) {
    let bits = output_bits(el, pin_name);
    sig.bits = bits;
    sig.mask = mask(bits);
    sig.name = pin_name.to_string();
}
