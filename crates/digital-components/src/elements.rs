//! Built-in element behaviours.
//!
//! Each entry transforms the already-resolved input signals and pre-allocated
//! output signals into nodes / model metadata (port of `core/**` classes).

use crate::peripherals;
use crate::pins::{
    SplitterPort, check_splitter_input_consistency, in_default, output_bits, parse_splitter_ports,
    splitter_bits,
};
use digital_core::attrs::{AttrValue, Attrs};
use digital_core::bits::{bits_down, bits_up, is_negative, mask, sign_extend, signed_flag_mask};
use digital_core::model::{
    AsyncInfo, CoreError, CoreResult, Model, Node, ScopeTriggerHandle, Signal, SignalId,
    SignalSetter, StatsEntry, WriteCtx,
};
use digital_core::testing_parser::JavaRandom;
use digital_formats::DigElement;

/// Java `Math.random() < 0.5` used by the RS flip-flops' undefined states.
fn random_bit() -> bool {
    use std::sync::atomic::{AtomicU64, Ordering};
    static STATE: AtomicU64 = AtomicU64::new(0);
    let mut cur = STATE.load(Ordering::Relaxed);
    loop {
        let mut x = if cur == 0 {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x9E37_79B9_7F4A_7C15)
                | 1
        } else {
            cur
        };
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        match STATE.compare_exchange_weak(cur, x, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 63) != 0,
            Err(v) => cur = v,
        }
    }
}

/// Java `Statistics` contribution of one element, using the model node class
/// simple name and the `Countable` getters (`data_bits`, `inputs`, `addr_bits`).
fn element_stats(el: &DigElement, input_count: usize) -> Option<StatsEntry> {
    let a = &el.attributes;
    let name = el.element_name.as_str();
    let bits = a.bits();
    let addr_bits = || a.int_or("AddrBits", 2).clamp(0, 64) as u32;
    Some(match name {
        "And" | "NAnd" | "Or" | "NOr" | "XOr" | "XNOr" => {
            StatsEntry::countable(name, bits, input_count as u32, 0)
        }
        "Not" => StatsEntry::countable("Not", bits, 1, 0),
        "BitCount" => StatsEntry::countable("BitCount", bits, 0, 0),
        "Add" | "Sub" | "Mul" | "Neg" | "Comparator" | "Div" | "BarrelShifter" => {
            StatsEntry::countable(name, bits, 0, 0)
        }
        "Multiplexer" => {
            let sel = a.int_or("Selector Bits", 1).clamp(0, 8) as u32;
            StatsEntry::countable("Multiplexer", bits, 1 << sel, sel)
        }
        "Demultiplexer" => {
            let sel = a.int_or("Selector Bits", 1).clamp(0, 8) as u32;
            StatsEntry::countable("Demultiplexer", bits, 0, sel)
        }
        "Decoder" => {
            let sel = a.int_or("Selector Bits", 1).clamp(0, 8) as u32;
            StatsEntry::countable("Decoder", 1, 0, sel)
        }
        "Driver" | "DriverInvSel" => StatsEntry::countable(name, bits, 0, 0),
        "D_FF" => StatsEntry::countable("FlipflopD", bits, 0, 0),
        "D_FF_AS" => StatsEntry::countable("FlipflopDAsync", bits, 0, 0),
        "JK_FF" => StatsEntry::plain("FlipflopJK"),
        "JK_FF_AS" => StatsEntry::plain("FlipflopJKAsync"),
        "RS_FF" => StatsEntry::plain("FlipflopRS"),
        "RS_FF_AS" => StatsEntry::plain("FlipflopRSAsync"),
        "T_FF" => StatsEntry::plain("FlipflopT"),
        "Counter" => StatsEntry::plain("Counter"),
        "CounterPreset" => StatsEntry::plain("CounterPreset"),
        "ROM" => StatsEntry::countable("ROM", bits, 0, addr_bits()),
        "ROMDualPort" => StatsEntry::countable("ROMDualPort", bits, 0, addr_bits()),
        "EEPROM" => StatsEntry::countable("EEPROM", bits, 0, addr_bits()),
        "RAMDualPort" | "EEPROMDualPort" | "RAMSinglePort" | "RAMSinglePortSel" | "RAMAsync"
        | "BlockRAMDualPort" | "RAMDualAccess" | "RegisterFile" => {
            StatsEntry::countable(name, bits, 0, addr_bits())
        }
        "Register" => StatsEntry::countable("Register", bits, 0, 0),
        "GraphicCard" => {
            let width = a.int_or("graphicWidth", 160).max(1) as usize;
            let height = a.int_or("graphicHeight", 100).max(1) as usize;
            let size = width.saturating_mul(height).saturating_mul(2).max(1);
            let mut a_bits = 1u32;
            while a_bits < 64 && (1u64 << a_bits) < size as u64 {
                a_bits += 1;
            }
            StatsEntry::countable("GraphicCard", bits, 0, a_bits)
        }
        "PriorityEncoder" => {
            let sel = a.int_or("Selector Bits", 1).clamp(1, 8) as u32;
            StatsEntry::countable("PriorityEncoder", 1, 1 << sel, 0)
        }
        "Monoflop" => StatsEntry::plain("Monoflop"),
        "Terminal" => StatsEntry::plain("Terminal"),
        "Keyboard" => StatsEntry::plain("Keyboard"),
        "VGA" => StatsEntry::plain("VGA"),
        "LedMatrix" => StatsEntry::plain("LedMatrix"),
        "Telnet" => StatsEntry::plain("Telnet"),
        "MIDI" => StatsEntry::plain("MIDI"),
        "StepperMotorUnipolar" => StatsEntry::plain("StepperMotorUnipolar"),
        "StepperMotorBipolar" => StatsEntry::plain("StepperMotorBipolar"),
        "PowerSupply" => StatsEntry::plain("PowerSupply"),
        "BusSplitter" => StatsEntry::plain("BusSplitter"),
        "LookUpTable" => StatsEntry::plain("LookUpTable"),
        "BitSelector" => StatsEntry::plain("BitSelector"),
        "Delay" => StatsEntry::plain("Delay"),
        "PRNG" => StatsEntry::plain("PRNG"),
        "PinControl" => StatsEntry::plain("PinControl"),
        _ => return None,
    })
}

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

// ---------------------------------------------------------------------------
// Arithmetic, multiplexing, sequential and memory elements
// ---------------------------------------------------------------------------

const LOWMASK: u64 = i64::MAX as u64;
const CARRYMASK: u64 = 1u64 << 63;

fn add_carry(x: u64, y: u64) -> bool {
    let c = ((x & LOWMASK).wrapping_add(y & LOWMASK)) & CARRYMASK != 0;
    let a = x & CARRYMASK != 0;
    let b = y & CARRYMASK != 0;
    (a && b) || ((a ^ b) && c)
}

fn sub_carry(x: u64, y: u64) -> bool {
    let c = ((x & LOWMASK).wrapping_sub(y & LOWMASK)) & CARRYMASK != 0;
    let a = x & CARRYMASK != 0;
    let b = y & CARRYMASK != 0;
    (!a && b) || ((a == b) && c)
}

struct AddNode {
    is_sub: bool,
    bits: u32,
    a_in: SignalId,
    b_in: SignalId,
    ci_in: SignalId,
    sum: SignalId,
    c_out: SignalId,
    a_val: u64,
    b_val: u64,
    c_val: u64,
}

impl Node for AddNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.a_val = signals[self.a_in].get_value();
        self.b_val = signals[self.b_in].get_value();
        self.c_val = signals[self.ci_in].get_value();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let (a, b, ci) = (self.a_val, self.b_val, self.c_val);
        if self.bits < 64 {
            let carry_bit = 1u64 << self.bits;
            let value = if self.is_sub {
                a.wrapping_sub(b).wrapping_sub(ci)
            } else {
                a.wrapping_add(b).wrapping_add(ci)
            };
            ctx.set(signals, self.sum, value)?;
            ctx.set_bool(signals, self.c_out, (value & carry_bit) != 0)?;
        } else if self.is_sub {
            let sum_ab = a.wrapping_sub(b);
            let value = sum_ab.wrapping_sub(ci);
            let carry = sub_carry(a, b) | sub_carry(sum_ab, ci);
            ctx.set(signals, self.sum, value)?;
            ctx.set_bool(signals, self.c_out, carry)?;
        } else {
            let sum_ab = a.wrapping_add(b);
            let value = sum_ab.wrapping_add(ci);
            let carry = add_carry(a, b) | add_carry(sum_ab, ci);
            ctx.set(signals, self.sum, value)?;
            ctx.set_bool(signals, self.c_out, carry)?;
        }
        Ok(())
    }
}

/// Java `Mul`: `a * b`, optionally signed; output width is `bits * 2`
/// (capped at 64). Java rejects inputs wider than 32 bits.
struct MulNode {
    bits: u32,
    signed: bool,
    a_in: SignalId,
    b_in: SignalId,
    out: SignalId,
    a_val: u64,
    b_val: u64,
}

impl Node for MulNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.a_val = signals[self.a_in].get_value();
        self.b_val = signals[self.b_in].get_value();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let product = if self.signed {
            let a = sign_extend(self.a_val, self.bits) as i64;
            let b = sign_extend(self.b_val, self.bits) as i64;
            a.wrapping_mul(b) as u64
        } else {
            self.a_val.wrapping_mul(self.b_val)
        };
        ctx.set(signals, self.out, product)
    }
}

/// Java `Div`: signed/unsigned divider with quotient and remainder.
struct DivNode {
    bits: u32,
    signed: bool,
    remainder_positive: bool,
    a_in: SignalId,
    b_in: SignalId,
    q_out: SignalId,
    r_out: SignalId,
    a_val: u64,
    b_val: u64,
}

impl Node for DivNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let raw_a = signals[self.a_in].get_value();
        let raw_b = signals[self.b_in].get_value();
        if self.signed {
            self.a_val = sign_extend(raw_a, self.bits);
            self.b_val = sign_extend(raw_b, self.bits);
        } else {
            self.a_val = raw_a;
            self.b_val = raw_b;
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let (q, r) = if self.signed {
            let av = self.a_val as i64;
            let mut bv = self.b_val as i64;
            if bv == 0 {
                bv = 1;
            }
            let mut q = av.wrapping_div(bv);
            let mut r = av.wrapping_rem(bv);
            if self.remainder_positive && r < 0 {
                if bv >= 0 {
                    r += bv;
                    q -= 1;
                } else {
                    r -= bv;
                    q += 1;
                }
            }
            (q as u64, r as u64)
        } else {
            let mut bv = self.b_val;
            if bv == 0 {
                bv = 1;
            }
            (self.a_val / bv, self.a_val % bv)
        };
        ctx.set(signals, self.q_out, q)?;
        ctx.set(signals, self.r_out, r)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarrelMode {
    Logical,
    Rotate,
    Arithmetic,
}

/// Java `BarrelShifter`: logical, rotate and arithmetic shifts in both
/// directions, with optional signed shift count.
struct BarrelShifterNode {
    bits: u32,
    shift_bits: u32,
    signed: bool,
    right: bool,
    mode: BarrelMode,
    in_sig: SignalId,
    shift_sig: SignalId,
    out: SignalId,
    in_val: u64,
    shift_val: u64,
}

impl Node for BarrelShifterNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.in_val = signals[self.in_sig].get_value();
        let raw = signals[self.shift_sig].get_value();
        self.shift_val = if self.signed {
            sign_extend(raw, self.shift_bits)
        } else {
            raw
        };
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let bits = self.bits;
        let in_val = self.in_val;
        let mut shift_val = self.shift_val as i64 as i32;
        if self.right {
            shift_val = shift_val.wrapping_neg();
        }
        let mut value: u64 = 0;
        if shift_val < 0 {
            let mut s = shift_val.wrapping_neg() as u32;
            if self.mode == BarrelMode::Rotate {
                s %= bits;
                value |= bits_up(in_val, bits.wrapping_sub(s));
            }
            value |= bits_down(in_val, s);
            if self.mode == BarrelMode::Arithmetic && is_negative(in_val, bits) {
                let mut m = mask(bits);
                m = bits_down(m, s);
                value |= !m;
            }
        } else {
            let mut s = shift_val as u32;
            if self.mode == BarrelMode::Rotate {
                s %= bits;
                value |= bits_down(in_val, bits.wrapping_sub(s));
            }
            value |= bits_up(in_val, s);
        }
        ctx.set(signals, self.out, value)
    }
}

/// Java `Neg`: two's complement negation (`-value`).
struct NegNode {
    input: SignalId,
    out: SignalId,
    value: u64,
}

impl Node for NegNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.value = signals[self.input].get_value();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.out, self.value.wrapping_neg())
    }
}

struct ComparatorNode {
    signed: bool,
    bits: u32,
    a_in: SignalId,
    b_in: SignalId,
    gt: SignalId,
    eq: SignalId,
    lt: SignalId,
    a_val: u64,
    b_val: u64,
}

impl Node for ComparatorNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let raw_a = signals[self.a_in].get_value();
        let raw_b = signals[self.b_in].get_value();
        if self.signed {
            self.a_val = sign_extend(raw_a, self.bits);
            self.b_val = sign_extend(raw_b, self.bits);
        } else {
            self.a_val = raw_a;
            self.b_val = raw_b;
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let (a, b) = (self.a_val, self.b_val);
        if a == b {
            ctx.set(signals, self.eq, 1)?;
            ctx.set(signals, self.lt, 0)?;
            ctx.set(signals, self.gt, 0)?;
        } else {
            ctx.set(signals, self.eq, 0)?;
            let less = if self.signed {
                (a as i64) < (b as i64)
            } else if self.bits < 64 {
                a < b
            } else {
                let msb = CARRYMASK;
                let lsb = !msb;
                let am = (a & msb) != 0;
                let bm = (b & msb) != 0;
                if am == bm {
                    (a & lsb) < (b & lsb)
                } else {
                    !am && bm
                }
            };
            ctx.set_bool(signals, self.lt, less)?;
            ctx.set_bool(signals, self.gt, !less)?;
        }
        Ok(())
    }
}

struct BitExtenderNode {
    in_sig: SignalId,
    out_sig: SignalId,
    in_bits: u32,
    cached: u64,
}

impl Node for BitExtenderNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.cached = signals[self.in_sig].get_value();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let sign_mask = signed_flag_mask(self.in_bits);
        let extend_mask = !mask(self.in_bits);
        let v = if (self.cached & sign_mask) == 0 {
            self.cached
        } else {
            self.cached | extend_mask
        };
        ctx.set(signals, self.out_sig, v)
    }
}

struct MuxNode {
    sel: SignalId,
    data: Vec<SignalId>,
    out: SignalId,
    cached: u64,
}

impl Node for MuxNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let n = signals[self.sel].get_value() as usize;
        let Some(&id) = self.data.get(n) else {
            return Err(CoreError::new("selector value out of range"));
        };
        self.cached = signals[id].get_value();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.out, self.cached)
    }
}

struct DemuxNode {
    decoder: bool,
    sel: SignalId,
    input: Option<SignalId>,
    outs: Vec<SignalId>,
    default_val: u64,
    old_sel: usize,
    sel_val: usize,
    value: u64,
}

impl Node for DemuxNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let n = signals[self.sel].get_value() as usize;
        if n >= self.outs.len() {
            return Err(CoreError::new("selector value out of range"));
        }
        self.sel_val = n;
        self.value = match self.input {
            Some(i) => signals[i].get_value(),
            None => 0,
        };
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let (off, on) = if self.decoder {
            (0u64, 1u64)
        } else {
            (self.default_val, self.value)
        };
        ctx.set(signals, self.outs[self.old_sel], off)?;
        ctx.set(signals, self.outs[self.sel_val], on)?;
        self.old_sel = self.sel_val;
        Ok(())
    }
}

struct DriverNode {
    input: SignalId,
    sel: SignalId,
    out: SignalId,
    invert_out: bool,
    inv_sel: bool,
    value: u64,
    sel_val: bool,
}

impl Node for DriverNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.value = signals[self.input].get_value();
        self.sel_val = signals[self.sel].get_bool();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let high_z = if self.inv_sel {
            self.sel_val
        } else {
            !self.sel_val
        };
        if high_z {
            ctx.set_high_z(signals, self.out)
        } else {
            let v = if self.invert_out {
                !self.value
            } else {
                self.value
            };
            ctx.set(signals, self.out, v)
        }
    }
}

struct DelayNode {
    input: SignalId,
    out: SignalId,
    delay: usize,
    buffer: Vec<u64>,
    pos: usize,
}

impl Node for DelayNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.buffer[self.pos] = signals[self.input].get_value();
        self.pos += 1;
        if self.pos >= self.delay {
            self.pos = 0;
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.out, self.buffer[self.pos])?;
        if self.delay > 1 {
            let first = self.buffer[0];
            if self.buffer.iter().any(|&v| v != first) {
                // Java Delay.writeOutputs calls Node.hasChanged() to be
                // evaluated again in the next micro step.
                ctx.retrigger();
            }
        }
        Ok(())
    }
}

struct DffNode {
    d: SignalId,
    clk: SignalId,
    q: SignalId,
    qn: SignalId,
    value: u64,
    last_clock: bool,
    async_set: Option<SignalId>,
    async_clr: Option<SignalId>,
}

impl Node for DffNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clock = signals[self.clk].get_bool();
        if clock && !self.last_clock {
            self.value = signals[self.d].get_value();
        }
        self.last_clock = clock;
        if let Some(s) = self.async_set {
            if signals[s].get_bool() {
                self.value = u64::MAX;
            } else if let Some(c) = self.async_clr
                && signals[c].get_bool()
            {
                self.value = 0;
            }
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.q, self.value)?;
        ctx.set(signals, self.qn, !self.value)
    }

    /// Java `FlipflopD.registerNodes` probe setter.
    fn set_probe_value(
        &mut self,
        signals: &mut [Signal],
        value: u64,
        _high_z: u64,
    ) -> CoreResult<Vec<SignalId>> {
        self.value = value;
        let mut changed = Vec::new();
        if signals[self.q].set_value_hz(self.value, 0)? {
            changed.push(self.q);
        }
        if signals[self.qn].set_value_hz(!self.value, 0)? {
            changed.push(self.qn);
        }
        Ok(changed)
    }
}

enum FfBitInputs {
    Jk { j: SignalId, k: SignalId },
    Toggle { enable: Option<SignalId> },
}

struct FfBitNode {
    inputs: FfBitInputs,
    clk: SignalId,
    q: SignalId,
    qn: SignalId,
    out: bool,
    last_clock: bool,
    async_set: Option<SignalId>,
    async_clr: Option<SignalId>,
}

impl Node for FfBitNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clock = signals[self.clk].get_bool();
        if clock && !self.last_clock {
            match &self.inputs {
                FfBitInputs::Jk { j, k } => {
                    let j = signals[*j].get_bool();
                    let k = signals[*k].get_bool();
                    if j && k {
                        self.out = !self.out;
                    } else if j {
                        self.out = true;
                    } else if k {
                        self.out = false;
                    }
                }
                FfBitInputs::Toggle { enable } => {
                    let toggle = match enable {
                        Some(e) => signals[*e].get_bool(),
                        None => true,
                    };
                    if toggle {
                        self.out = !self.out;
                    }
                }
            }
        }
        self.last_clock = clock;
        // Java `FlipflopJKAsync`: level-sensitive async Set (wins) / Clr.
        if let Some(s) = self.async_set {
            if signals[s].get_bool() {
                self.out = true;
            } else if let Some(c) = self.async_clr
                && signals[c].get_bool()
            {
                self.out = false;
            }
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set_bool(signals, self.q, self.out)?;
        ctx.set_bool(signals, self.qn, !self.out)
    }

    /// Java `FlipflopBit.registerNodes` probe setter.
    fn set_probe_value(
        &mut self,
        signals: &mut [Signal],
        value: u64,
        _high_z: u64,
    ) -> CoreResult<Vec<SignalId>> {
        self.out = value != 0;
        let mut changed = Vec::new();
        if signals[self.q].set_value_hz(u64::from(self.out), 0)? {
            changed.push(self.q);
        }
        if signals[self.qn].set_value_hz(u64::from(!self.out), 0)? {
            changed.push(self.qn);
        }
        Ok(changed)
    }
}

struct RsFfNode {
    s: SignalId,
    clk: SignalId,
    r: SignalId,
    q: SignalId,
    qn: SignalId,
    out: bool,
    last_clock: bool,
}

impl Node for RsFfNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clock = signals[self.clk].get_bool();
        if clock && !self.last_clock {
            let s = signals[self.s].get_bool();
            let r = signals[self.r].get_bool();
            if s {
                if r {
                    self.out = random_bit();
                } else {
                    self.out = true;
                }
            } else if r {
                self.out = false;
            }
        }
        self.last_clock = clock;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set_bool(signals, self.q, self.out)?;
        ctx.set_bool(signals, self.qn, !self.out)
    }

    /// Java `FlipflopBit.registerNodes` probe setter.
    fn set_probe_value(
        &mut self,
        signals: &mut [Signal],
        value: u64,
        _high_z: u64,
    ) -> CoreResult<Vec<SignalId>> {
        self.out = value != 0;
        let mut changed = Vec::new();
        if signals[self.q].set_value_hz(u64::from(self.out), 0)? {
            changed.push(self.q);
        }
        if signals[self.qn].set_value_hz(u64::from(!self.out), 0)? {
            changed.push(self.qn);
        }
        Ok(changed)
    }
}

struct RsFfAsyncNode {
    s: SignalId,
    r: SignalId,
    q: SignalId,
    qn: SignalId,
    q_val: bool,
    qn_val: bool,
}

impl Node for RsFfAsyncNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let s = signals[self.s].get_bool();
        let r = signals[self.r].get_bool();
        if s {
            if r {
                self.q_val = false;
                self.qn_val = false;
            } else {
                self.q_val = true;
                self.qn_val = false;
            }
        } else if r {
            self.q_val = false;
            self.qn_val = true;
        } else if !self.q_val && !self.qn_val {
            if random_bit() {
                self.q_val = true;
            } else {
                self.qn_val = true;
            }
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set_bool(signals, self.q, self.q_val)?;
        ctx.set_bool(signals, self.qn, self.qn_val)
    }

    /// Java `FlipflopBit.registerNodes` probe setter.
    fn set_probe_value(
        &mut self,
        signals: &mut [Signal],
        value: u64,
        _high_z: u64,
    ) -> CoreResult<Vec<SignalId>> {
        self.q_val = value != 0;
        self.qn_val = !self.q_val;
        let mut changed = Vec::new();
        if signals[self.q].set_value_hz(u64::from(self.q_val), 0)? {
            changed.push(self.q);
        }
        if signals[self.qn].set_value_hz(u64::from(self.qn_val), 0)? {
            changed.push(self.qn);
        }
        Ok(changed)
    }
}

struct BitCountNode {
    input: SignalId,
    out: SignalId,
    value: u64,
}

impl Node for BitCountNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.value = u64::from(signals[self.input].value.count_ones());
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.out, self.value)
    }
}

struct CounterNode {
    en: SignalId,
    clk: SignalId,
    clr: SignalId,
    out: SignalId,
    ovf: SignalId,
    max_value: u64,
    counter: u64,
    last_clock: bool,
    ovf_out: bool,
}

impl Node for CounterNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clock = signals[self.clk].get_bool();
        let enable = signals[self.en].get_bool();
        if clock && !self.last_clock {
            if enable {
                if self.counter == self.max_value {
                    self.counter = 0;
                } else {
                    self.counter = self.counter.wrapping_add(1);
                }
            }
            if signals[self.clr].get_bool() {
                self.counter = 0;
            }
        }
        self.last_clock = clock;
        self.ovf_out = self.counter == self.max_value && enable;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set_bool(signals, self.ovf, self.ovf_out)?;
        ctx.set(signals, self.out, self.counter)
    }

    /// Java `Counter.registerNodes` probe setter.
    fn set_probe_value(
        &mut self,
        signals: &mut [Signal],
        value: u64,
        _high_z: u64,
    ) -> CoreResult<Vec<SignalId>> {
        self.counter = value;
        let enable = signals[self.en].get_bool();
        self.ovf_out = self.counter == self.max_value && enable;
        let mut changed = Vec::new();
        if signals[self.out].set_value_hz(self.counter, 0)? {
            changed.push(self.out);
        }
        if signals[self.ovf].set_value_hz(u64::from(self.ovf_out), 0)? {
            changed.push(self.ovf);
        }
        Ok(changed)
    }
}

struct PowerSupplyNode {
    vcc: SignalId,
    gnd: SignalId,
}

impl Node for PowerSupplyNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let v = &signals[self.vcc];
        if v.high_z != 0 || v.value != 1 {
            return Err(CoreError::new("Error in wiring of power supply at VCC."));
        }
        let g = &signals[self.gnd];
        if g.high_z != 0 || g.value != 0 {
            return Err(CoreError::new("Error in wiring of power supply at GND."));
        }
        Ok(())
    }

    fn write(&mut self, _signals: &mut [Signal], _ctx: &mut WriteCtx) -> CoreResult<()> {
        Ok(())
    }
}

/// Java `ElementAttributes.isProgramMemory()`.
fn attr_is_program_memory(a: &Attrs) -> bool {
    a.label().contains("PROGRAM MEMORY") || a.bool_or("isProgramMemory", false)
}

/// Java `DataField.setData(addr, value)`: grows the field like the original
/// (`max(addr * 2, 32)` entries).
fn data_field_set(memory: &mut Vec<u64>, addr: usize, value: u64) {
    if addr >= memory.len() {
        let new_len = addr.saturating_mul(2).max(32);
        memory.resize(new_len, 0);
    }
    memory[addr] = value;
}

struct RamDualPortNode {
    addr: SignalId,
    din: SignalId,
    str_in: SignalId,
    clk: SignalId,
    ld_in: SignalId,
    out: SignalId,
    memory: Vec<u64>,
    mem_addr: usize,
    last_clk: bool,
    ld: bool,
    label: String,
    is_program_memory: bool,
}

impl Node for RamDualPortNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clk = signals[self.clk].get_bool();
        let mut str_hi = false;
        let mut data = 0u64;
        if !self.last_clk && clk {
            str_hi = signals[self.str_in].get_bool();
            if str_hi {
                data = signals[self.din].get_value();
            }
        }
        let ld = signals[self.ld_in].get_bool();
        if ld || str_hi {
            self.mem_addr = signals[self.addr].get_value() as usize;
        }
        if str_hi {
            if self.mem_addr >= self.memory.len() {
                self.memory.resize(self.mem_addr + 1, 0);
            }
            self.memory[self.mem_addr] = data;
        }
        self.last_clk = clk;
        self.ld = ld;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.ld {
            let word = self.memory.get(self.mem_addr).copied().unwrap_or(0);
            ctx.set(signals, self.out, word)
        } else {
            ctx.set_high_z(signals, self.out)
        }
    }

    fn is_program_memory(&self) -> bool {
        self.is_program_memory
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        // Java `DataField.setDataFrom`: replace the stored array by a copy.
        self.memory = data.to_vec();
    }

    fn ram_label(&self) -> Option<&str> {
        Some(&self.label)
    }

    fn set_ram_word(&mut self, addr: usize, value: u64) {
        data_field_set(&mut self.memory, addr, value);
    }
}

struct EepromNode {
    addr: SignalId,
    cs: SignalId,
    we: SignalId,
    oe: SignalId,
    data_in: SignalId,
    out: SignalId,
    memory: Vec<u64>,
    read_addr: usize,
    write_addr: usize,
    cs_val: bool,
    oe_val: bool,
    we_val: bool,
    last_write: bool,
    label: String,
    is_program_memory: bool,
}

impl Node for EepromNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let cs = signals[self.cs].get_bool();
        if cs {
            self.read_addr = signals[self.addr].get_value() as usize;
            self.oe_val = signals[self.oe].get_bool();
        }
        self.cs_val = cs;
        let we = signals[self.we].get_bool();
        self.we_val = we;
        let writing = cs && we;
        if writing && !self.last_write {
            self.write_addr = signals[self.addr].get_value() as usize;
        }
        if !writing && self.last_write {
            let data = signals[self.data_in].get_value();
            if self.write_addr >= self.memory.len() {
                self.memory.resize(self.write_addr + 1, 0);
            }
            self.memory[self.write_addr] = data;
        }
        self.last_write = writing;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.cs_val && self.oe_val && !self.we_val {
            let word = self.memory.get(self.read_addr).copied().unwrap_or(0);
            ctx.set(signals, self.out, word)
        } else {
            ctx.set_high_z(signals, self.out)
        }
    }

    fn is_program_memory(&self) -> bool {
        self.is_program_memory
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        self.memory = data.to_vec();
    }

    fn ram_label(&self) -> Option<&str> {
        Some(&self.label)
    }

    fn set_ram_word(&mut self, addr: usize, value: u64) {
        data_field_set(&mut self.memory, addr, value);
    }
}

struct RamSinglePortSelNode {
    addr: SignalId,
    cs: SignalId,
    we: SignalId,
    oe: SignalId,
    data_in: SignalId,
    out: SignalId,
    memory: Vec<u64>,
    mem_addr: usize,
    cs_val: bool,
    oe_val: bool,
    we_val: bool,
    label: String,
    is_program_memory: bool,
}

impl Node for RamSinglePortSelNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let cs = signals[self.cs].get_bool();
        self.cs_val = cs;
        if cs {
            self.mem_addr = signals[self.addr].get_value() as usize;
            self.oe_val = signals[self.oe].get_bool();
            self.we_val = signals[self.we].get_bool();
            if self.we_val {
                let data = signals[self.data_in].get_value();
                if self.mem_addr >= self.memory.len() {
                    self.memory.resize(self.mem_addr + 1, 0);
                }
                self.memory[self.mem_addr] = data;
            }
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.cs_val && self.oe_val && !self.we_val {
            let word = self.memory.get(self.mem_addr).copied().unwrap_or(0);
            ctx.set(signals, self.out, word)
        } else {
            ctx.set_high_z(signals, self.out)
        }
    }

    fn is_program_memory(&self) -> bool {
        self.is_program_memory
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        self.memory = data.to_vec();
    }

    fn ram_label(&self) -> Option<&str> {
        Some(&self.label)
    }

    fn set_ram_word(&mut self, addr: usize, value: u64) {
        data_field_set(&mut self.memory, addr, value);
    }
}

struct BusSplitterNode {
    oe: SignalId,
    common_in: SignalId,
    ins: Vec<SignalId>,
    common_out: SignalId,
    outs: Vec<SignalId>,
    oe_val: bool,
    common_d: u64,
    common_z: u64,
}

impl Node for BusSplitterNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let oe = signals[self.oe].get_bool();
        self.oe_val = oe;
        if oe {
            let s = &signals[self.common_in];
            self.common_d = s.value;
            self.common_z = s.high_z;
        } else {
            let mut d = 0u64;
            let mut z = 0u64;
            for (i, &id) in self.ins.iter().enumerate() {
                let s = &signals[id];
                let bit = 1u64 << i;
                if s.get_bool() {
                    d |= bit;
                }
                if s.high_z != 0 {
                    z |= bit;
                }
            }
            self.common_d = d;
            self.common_z = z;
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.oe_val {
            ctx.set_high_z(signals, self.common_out)?;
            for (i, &out_id) in self.outs.iter().enumerate() {
                let bit = 1u64 << i;
                if (self.common_z & bit) != 0 {
                    ctx.set_high_z(signals, out_id)?;
                } else {
                    ctx.set_bool(signals, out_id, (self.common_d & bit) != 0)?;
                }
            }
        } else {
            for &out_id in &self.outs {
                ctx.set_high_z(signals, out_id)?;
            }
            ctx.set_raw(signals, self.common_out, self.common_d, self.common_z)?;
        }
        Ok(())
    }
}

struct DiodeNode {
    input: SignalId,
    out: SignalId,
    backward: bool,
    blown: bool,
    cached: (u64, u64),
}

impl Node for DiodeNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let s = &signals[self.input];
        self.cached = (s.value, s.high_z);
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.blown {
            return ctx.set_high_z(signals, self.out);
        }
        let (v, hz) = self.cached;
        if hz != 0 {
            return ctx.set_high_z(signals, self.out);
        }
        let high = v != 0;
        if self.backward {
            // DiodeBackward: in=1 => highZ (pulled up); in=0 => drive 0
            if high {
                ctx.set_high_z(signals, self.out)
            } else {
                ctx.set(signals, self.out, 0)
            }
        } else {
            // DiodeForward: in=1 => drive 1; in=0 => highZ (pulled down)
            if high {
                ctx.set(signals, self.out, 1)
            } else {
                ctx.set_high_z(signals, self.out)
            }
        }
    }
}

struct RegisterNode {
    d: SignalId,
    clk: SignalId,
    en: SignalId,
    q: SignalId,
    value: u64,
    last_clock: bool,
}

impl Node for RegisterNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clock = signals[self.clk].get_bool();
        if clock && !self.last_clock && signals[self.en].get_bool() {
            self.value = signals[self.d].get_value();
        }
        self.last_clock = clock;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.q, self.value)
    }

    /// Java `Register.registerNodes` probe setter (`setValue`).
    fn set_probe_value(
        &mut self,
        signals: &mut [Signal],
        value: u64,
        _high_z: u64,
    ) -> CoreResult<Vec<SignalId>> {
        self.value = value;
        let mut changed = Vec::new();
        if signals[self.q].set_value_hz(self.value, 0)? {
            changed.push(self.q);
        }
        Ok(changed)
    }
}

struct RomNode {
    addr: SignalId,
    sel: SignalId,
    out: SignalId,
    data: Vec<u64>,
    addr_val: usize,
    sel_val: bool,
    is_program_memory: bool,
}

impl Node for RomNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.addr_val = signals[self.addr].get_value() as usize;
        self.sel_val = signals[self.sel].get_bool();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.sel_val {
            let word = self.data.get(self.addr_val).copied().unwrap_or(0);
            ctx.set(signals, self.out, word)
        } else {
            ctx.set_high_z(signals, self.out)
        }
    }

    fn is_program_memory(&self) -> bool {
        self.is_program_memory
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        // Java `ROM.setProgramMemory` -> `setData(DataField)` (replaces data).
        self.data = data.to_vec();
    }
}

/// Java `ROMDualPort`: two independent read ports with high-Z outputs.
struct RomDualPortNode {
    addr1: SignalId,
    sel1: SignalId,
    addr2: SignalId,
    sel2: SignalId,
    out1: SignalId,
    out2: SignalId,
    data: Vec<u64>,
    addr1_val: usize,
    sel1_val: bool,
    addr2_val: usize,
    sel2_val: bool,
    is_program_memory: bool,
}

impl Node for RomDualPortNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.addr1_val = signals[self.addr1].get_value() as usize;
        self.sel1_val = signals[self.sel1].get_bool();
        self.addr2_val = signals[self.addr2].get_value() as usize;
        self.sel2_val = signals[self.sel2].get_bool();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.sel1_val {
            let word = self.data.get(self.addr1_val).copied().unwrap_or(0);
            ctx.set(signals, self.out1, word)?;
        } else {
            ctx.set_high_z(signals, self.out1)?;
        }
        if self.sel2_val {
            let word = self.data.get(self.addr2_val).copied().unwrap_or(0);
            ctx.set(signals, self.out2, word)?;
        } else {
            ctx.set_high_z(signals, self.out2)?;
        }
        Ok(())
    }

    fn is_program_memory(&self) -> bool {
        self.is_program_memory
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        self.data = data.to_vec();
    }
}

struct SplitterNode {
    inputs: Vec<SplitterPort>,
    outputs: Vec<SplitterPort>,
    in_sigs: Vec<SignalId>,
    out_sigs: Vec<SignalId>,
    cached: Vec<(u64, u64)>,
}

impl Node for SplitterNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.cached.clear();
        for &id in &self.in_sigs {
            self.cached.push((signals[id].value, signals[id].high_z));
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        for (oi, out_port) in self.outputs.iter().enumerate() {
            let out_pos = out_port.pos;
            let out_bits = out_port.bits;
            let mut value = 0u64;
            let mut high_z = 0u64;
            for (ii, in_port) in self.inputs.iter().enumerate() {
                let in_pos = in_port.pos;
                let in_bits = in_port.bits;
                if in_pos + in_bits <= out_pos || out_pos + out_bits <= in_pos {
                    continue;
                }
                let (in_v, in_hz) = self.cached[ii];
                if out_pos >= in_pos && out_pos + out_bits <= in_pos + in_bits {
                    let bit_pos = (out_pos - in_pos) as u32;
                    value = in_v >> bit_pos;
                    high_z = in_hz >> bit_pos;
                    break;
                }
                if out_pos <= in_pos && in_pos + in_bits <= out_pos + out_bits {
                    let bit_pos = (in_pos - out_pos) as u32;
                    let m = !bits_up(mask(in_bits as u32), bit_pos);
                    value = (value & m) | (in_v << bit_pos);
                    high_z = (high_z & m) | (in_hz << bit_pos);
                    continue;
                }
                if in_pos < out_pos {
                    let bits_to_copy = (in_pos + in_bits - out_pos) as u32;
                    let m = !mask(bits_to_copy);
                    let shift = (out_pos - in_pos) as u32;
                    value = (value & m) | (in_v >> shift);
                    high_z = (high_z & m) | (in_hz >> shift);
                    continue;
                }
                let bits_to_copy = (out_pos + out_bits - in_pos) as u32;
                let shift = (in_pos - out_pos) as u32;
                let m = !bits_up(mask(bits_to_copy), shift);
                value = (value & m) | (in_v << shift);
                high_z = (high_z & m) | (in_hz << shift);
            }
            ctx.set_raw(signals, self.out_sigs[oi], value, high_z)?;
        }
        Ok(())
    }
}

fn parse_hex_digits(s: &str) -> CoreResult<u64> {
    // Java `Bits.decode(str, 0, 16)`: every character is a radix-16 digit.
    let mut val = 0u64;
    for ch in s.chars() {
        let Some(d) = ch.to_digit(16) else {
            return Err(CoreError::new(format!("invalid data field value: {s}")));
        };
        val = val.wrapping_mul(16).wrapping_add(d as u64);
    }
    Ok(val)
}

/// Java `DataFieldConverter.unmarshal` (text format: comma separated hex
/// numbers, `count*value` repeats; decoded into a field trimmed of trailing
/// zeros).
fn parse_data_field(v: Option<&AttrValue>) -> CoreResult<Vec<u64>> {
    let Some(attr) = v else {
        return Ok(Vec::new());
    };
    let text = attr.as_text().to_string();
    let mut data: Vec<u64> = Vec::new();
    let mut i = 0usize;
    for tok in text.split(',') {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(p) = t.find('*') {
            let count: usize = t[..p]
                .trim()
                .parse()
                .map_err(|_| CoreError::new(format!("invalid data field count: {t}")))?;
            let val = parse_hex_digits(t[p + 1..].trim())?;
            for _ in 0..count {
                if i >= data.len() {
                    data.resize(i + 1, 0);
                }
                data[i] = val;
                i += 1;
            }
        } else {
            let val = parse_hex_digits(t)?;
            if i >= data.len() {
                data.resize(i + 1, 0);
            }
            data[i] = val;
            i += 1;
        }
    }
    while data.last() == Some(&0) {
        data.pop();
    }
    Ok(data)
}

/// Creates the element's model contribution. `inputs` and `outputs` are
/// ordered by the pin declaration order from [`crate::pins::element_pins`].
struct BitSelectorNode {
    input: SignalId,
    sel: SignalId,
    out: SignalId,
    value: u64,
    sel_val: u64,
}

impl Node for BitSelectorNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.value = signals[self.input].get_value();
        self.sel_val = signals[self.sel].get_value();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let bit = (self.value >> (self.sel_val & 63)) & 1;
        ctx.set_bool(signals, self.out, bit != 0)
    }
}

struct PriorityEncoderNode {
    inputs: Vec<SignalId>,
    num: SignalId,
    any: SignalId,
    sel: u64,
    any_val: bool,
}

impl Node for PriorityEncoderNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let mut sel = 0u64;
        let mut any = false;
        for (i, &id) in self.inputs.iter().enumerate() {
            if signals[id].get_bool() {
                sel = i as u64;
                any = true;
            }
        }
        self.sel = sel;
        self.any_val = any;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.num, self.sel)?;
        ctx.set_bool(signals, self.any, self.any_val)
    }
}

/// Probe in counter mode (`UP`/`DOWN`/`BOTH`): counts input edges.
struct ProbeNode {
    input: SignalId,
    out: SignalId,
    mode: u8,
    last: bool,
    counter: u64,
}

impl Node for ProbeNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let now = signals[self.input].get_bool();
        let inc = match self.mode {
            1 => !self.last && now,
            2 => self.last && !now,
            _ => self.last != now,
        };
        if inc {
            self.counter = self.counter.wrapping_add(1);
        }
        self.last = now;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.out, self.counter)
    }
}

struct CounterPresetNode {
    en: SignalId,
    clk: SignalId,
    dir: SignalId,
    data_in: SignalId,
    ld: SignalId,
    clr: SignalId,
    out: SignalId,
    ovf: SignalId,
    max_value: u64,
    counter: u64,
    last_clock: bool,
    ovf_out: bool,
}

impl Node for CounterPresetNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clock = signals[self.clk].get_bool();
        let enable = signals[self.en].get_bool();
        let dir = signals[self.dir].get_bool();
        if clock && !self.last_clock {
            if enable {
                if dir {
                    if self.counter == 0 {
                        self.counter = self.max_value;
                    } else {
                        self.counter -= 1;
                    }
                } else if self.counter == self.max_value {
                    self.counter = 0;
                } else {
                    self.counter += 1;
                }
            }
            if signals[self.clr].get_bool() {
                self.counter = 0;
            } else if signals[self.ld].get_bool() {
                self.counter = signals[self.data_in].get_value();
            }
        }
        self.ovf_out = if dir {
            self.counter == 0 && enable
        } else {
            self.counter == self.max_value && enable
        };
        self.last_clock = clock;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set_bool(signals, self.ovf, self.ovf_out)?;
        ctx.set(signals, self.out, self.counter)
    }

    fn set_probe_value(
        &mut self,
        signals: &mut [Signal],
        value: u64,
        _high_z: u64,
    ) -> CoreResult<Vec<SignalId>> {
        self.counter = value;
        let enable = signals[self.en].get_bool();
        let dir = signals[self.dir].get_bool();
        self.ovf_out = if dir {
            self.counter == 0 && enable
        } else {
            self.counter == self.max_value && enable
        };
        let mut changed = Vec::new();
        if signals[self.out].set_value_hz(self.counter, 0)? {
            changed.push(self.out);
        }
        if signals[self.ovf].set_value_hz(u64::from(self.ovf_out), 0)? {
            changed.push(self.ovf);
        }
        Ok(changed)
    }
}

struct LookUpTableNode {
    inputs: Vec<SignalId>,
    out: SignalId,
    data: Vec<u64>,
    value: u64,
}

impl Node for LookUpTableNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let mut addr = 0usize;
        for (i, &id) in self.inputs.iter().enumerate() {
            if signals[id].get_value() != 0 {
                addr |= 1usize << i;
            }
        }
        let word = self.data.get(addr).copied().unwrap_or(0);
        self.value = word;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.out, self.value)
    }
}

struct RamAsyncNode {
    addr: SignalId,
    data_in: SignalId,
    we: SignalId,
    out: SignalId,
    out_val: u64,
    memory: Vec<u64>,
    label: String,
    is_program_memory: bool,
}

impl Node for RamAsyncNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let addr = signals[self.addr].get_value() as usize;
        if signals[self.we].get_bool() {
            data_field_set(&mut self.memory, addr, signals[self.data_in].get_value());
        }
        self.out_val = self.memory.get(addr).copied().unwrap_or(0);
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.out, self.out_val)
    }

    fn is_program_memory(&self) -> bool {
        self.is_program_memory
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        self.memory = data.to_vec();
    }

    fn ram_label(&self) -> Option<&str> {
        Some(&self.label)
    }

    fn set_ram_word(&mut self, addr: usize, value: u64) {
        data_field_set(&mut self.memory, addr, value);
    }
}

struct BlockRamDualPortNode {
    addr: SignalId,
    din: SignalId,
    str_in: SignalId,
    clk: SignalId,
    out: SignalId,
    memory: Vec<u64>,
    last_clk: bool,
    out_val: u64,
    label: String,
    is_program_memory: bool,
}

impl Node for BlockRamDualPortNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clk = signals[self.clk].get_bool();
        if !self.last_clk && clk {
            let addr = signals[self.addr].get_value() as usize;
            self.out_val = self.memory.get(addr).copied().unwrap_or(0);
            if signals[self.str_in].get_bool() {
                data_field_set(&mut self.memory, addr, signals[self.din].get_value());
            }
        }
        self.last_clk = clk;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.out, self.out_val)
    }

    fn is_program_memory(&self) -> bool {
        self.is_program_memory
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        self.memory = data.to_vec();
    }

    fn ram_label(&self) -> Option<&str> {
        Some(&self.label)
    }

    fn set_ram_word(&mut self, addr: usize, value: u64) {
        data_field_set(&mut self.memory, addr, value);
    }
}

struct RamDualAccessNode {
    str_in: SignalId,
    clk: SignalId,
    ld: SignalId,
    addr1: SignalId,
    data1: SignalId,
    addr2: SignalId,
    out1: SignalId,
    out2: SignalId,
    memory: Vec<u64>,
    cur_addr1: usize,
    cur_addr2: usize,
    last_clk: bool,
    ld_val: bool,
    label: String,
    is_program_memory: bool,
}

impl Node for RamDualAccessNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clk = signals[self.clk].get_bool();
        let mut str_hi = false;
        let mut data = 0u64;
        if !self.last_clk && clk {
            str_hi = signals[self.str_in].get_bool();
            if str_hi {
                data = signals[self.data1].get_value();
            }
        }
        self.ld_val = signals[self.ld].get_bool();
        if self.ld_val || str_hi {
            self.cur_addr1 = signals[self.addr1].get_value() as usize;
        }
        if str_hi {
            data_field_set(&mut self.memory, self.cur_addr1, data);
        }
        self.cur_addr2 = signals[self.addr2].get_value() as usize;
        self.last_clk = clk;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.ld_val {
            let word = self.memory.get(self.cur_addr1).copied().unwrap_or(0);
            ctx.set(signals, self.out1, word)?;
        } else {
            ctx.set_high_z(signals, self.out1)?;
        }
        let word2 = self.memory.get(self.cur_addr2).copied().unwrap_or(0);
        ctx.set(signals, self.out2, word2)
    }

    fn is_program_memory(&self) -> bool {
        self.is_program_memory
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        self.memory = data.to_vec();
    }

    fn ram_label(&self) -> Option<&str> {
        Some(&self.label)
    }

    fn set_ram_word(&mut self, addr: usize, value: u64) {
        data_field_set(&mut self.memory, addr, value);
    }
}

struct RegisterFileNode {
    din: SignalId,
    we: SignalId,
    rw: SignalId,
    clk: SignalId,
    ra: SignalId,
    rb: SignalId,
    da: SignalId,
    db: SignalId,
    memory: Vec<u64>,
    last_clk: bool,
    val_a: u64,
    val_b: u64,
    label: String,
}

impl Node for RegisterFileNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let clk = signals[self.clk].get_bool();
        if !self.last_clk && clk && signals[self.we].get_bool() {
            let rw = signals[self.rw].get_value() as usize;
            data_field_set(&mut self.memory, rw, signals[self.din].get_value());
        }
        let ra = signals[self.ra].get_value() as usize;
        let rb = signals[self.rb].get_value() as usize;
        self.val_a = self.memory.get(ra).copied().unwrap_or(0);
        self.val_b = self.memory.get(rb).copied().unwrap_or(0);
        self.last_clk = clk;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.da, self.val_a)?;
        ctx.set(signals, self.db, self.val_b)
    }

    fn set_program_memory(&mut self, data: &[u64]) {
        self.memory = data.to_vec();
    }

    fn ram_label(&self) -> Option<&str> {
        Some(&self.label)
    }

    fn set_ram_word(&mut self, addr: usize, value: u64) {
        data_field_set(&mut self.memory, addr, value);
    }
}

struct PrngNode {
    s: SignalId,
    se: SignalId,
    ne: SignalId,
    c: SignalId,
    r: SignalId,
    mask: u64,
    value: u64,
    rng: JavaRandom,
    last_c: bool,
}

impl Node for PrngNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let c = signals[self.c].get_bool();
        if c && !self.last_c {
            if signals[self.se].get_bool() {
                self.rng.set_seed(signals[self.s].get_value() as i64);
            }
            if signals[self.ne].get_bool() {
                self.value = (self.rng.next_long() as u64) & self.mask;
            }
        }
        self.last_c = c;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set(signals, self.r, self.value)
    }
}

struct PinControlNode {
    wr: SignalId,
    oe: SignalId,
    pin_in: SignalId,
    rd: SignalId,
    pin_out: SignalId,
    mask: u64,
    wr_val: u64,
    oe_val: bool,
    rd_val: u64,
}

impl Node for PinControlNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        self.wr_val = signals[self.wr].get_value();
        self.oe_val = signals[self.oe].get_bool();
        self.rd_val = signals[self.pin_in].get_value();
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if self.oe_val {
            ctx.set_raw(signals, self.rd, self.wr_val, 0)?;
            ctx.set_raw(signals, self.pin_out, self.wr_val, 0)
        } else {
            ctx.set_raw(signals, self.pin_out, 0, self.mask)?;
            ctx.set_raw(signals, self.rd, self.rd_val, 0)
        }
    }
}

struct MonoflopNode {
    c: SignalId,
    r: SignalId,
    q: SignalId,
    qn: SignalId,
    global_clock: SignalId,
    out: bool,
    counter: i64,
    delay: i64,
    last_c: bool,
    last_gc: bool,
}

impl Node for MonoflopNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        let c = signals[self.c].get_bool();
        if signals[self.r].get_bool() {
            self.out = false;
        } else if c && !self.last_c {
            self.counter = self.delay;
            self.out = true;
        }
        self.last_c = c;
        let gc = signals[self.global_clock].get_bool();
        if gc && !self.last_gc && self.counter > 0 {
            self.counter -= 1;
            if self.counter == 0 {
                self.out = false;
            }
        }
        self.last_gc = gc;
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        ctx.set_bool(signals, self.q, self.out)?;
        ctx.set_bool(signals, self.qn, !self.out)
    }

    fn set_probe_value(
        &mut self,
        signals: &mut [Signal],
        value: u64,
        _high_z: u64,
    ) -> CoreResult<Vec<SignalId>> {
        self.out = value != 0;
        let mut changed = Vec::new();
        if signals[self.q].set_value_hz(u64::from(self.out), 0)? {
            changed.push(self.q);
        }
        if signals[self.qn].set_value_hz(u64::from(!self.out), 0)? {
            changed.push(self.qn);
        }
        Ok(changed)
    }
}

/// Instantiates a `Monoflop` once all clocks are known (`Model.init` in Java
/// checks that exactly one clock component exists).
pub fn instantiate_monoflop(
    el: &DigElement,
    inputs: &[SignalId],
    outputs: &[SignalId],
    model: &mut Model,
    global_clock: SignalId,
) -> CoreResult<()> {
    let a = &el.attributes;
    model.add_stats(StatsEntry::plain("Monoflop"));
    check_bits(&model.signals[inputs[0]], 1)?;
    check_bits(&model.signals[inputs[1]], 1)?;
    let delay = a.int_or("timerDelay", 1).max(1);
    let out = a.int_or("Default", 0) > 0;
    let counter = if out { delay } else { 0 };
    {
        let s = &mut model.signals[outputs[0]];
        s.value = u64::from(out);
        s.high_z = 0;
    }
    {
        let s = &mut model.signals[outputs[1]];
        s.value = u64::from(!out);
        s.high_z = 0;
    }
    let node = MonoflopNode {
        c: inputs[0],
        r: inputs[1],
        q: outputs[0],
        qn: outputs[1],
        global_clock,
        out,
        counter,
        delay,
        last_c: false,
        last_gc: false,
    };
    let nid = model.add_node(&[inputs[0], inputs[1], global_clock], Box::new(node));
    if a.bool_or("valueIsProbe", false) {
        model.add_probe_signal(outputs[0], &a.label(), nid, None);
    }
    Ok(())
}

/// `Stop` element (SIM-05): closes the model when its input is high.
struct StopNode {
    input: SignalId,
}

impl Node for StopNode {
    fn read(&mut self, _signals: &[Signal]) -> CoreResult<()> {
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        if signals[self.input].get_bool() {
            ctx.request_stop();
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TriggerEdge {
    Rising,
    Falling,
    Both,
}

/// `ScopeTrigger` element (SIM-07): fires on the configured edge of `T`.
struct ScopeTriggerNode {
    clock: SignalId,
    last_clock: bool,
    mode: TriggerEdge,
    handle: ScopeTriggerHandle,
}

impl Node for ScopeTriggerNode {
    fn read(&mut self, _signals: &[Signal]) -> CoreResult<()> {
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], _ctx: &mut WriteCtx) -> CoreResult<()> {
        let clock = signals[self.clock].get_bool();
        if clock != self.last_clock {
            let fire = match self.mode {
                TriggerEdge::Rising => !self.last_clock && clock,
                TriggerEdge::Falling => self.last_clock && !clock,
                TriggerEdge::Both => true,
            };
            if fire {
                self.handle
                    .triggered
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                self.handle
                    .count
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
        self.last_clock = clock;
        Ok(())
    }
}

pub fn instantiate(
    el: &DigElement,
    inputs: &[SignalId],
    outputs: &[SignalId],
    model: &mut Model,
) -> CoreResult<()> {
    instantiate_with_root(el, inputs, outputs, model, None)
}

/// Like [`instantiate`], with the top-level circuit directory used to resolve
/// external code files (`ExternalFile` `CodeFile`).
pub fn instantiate_with_root(
    el: &DigElement,
    inputs: &[SignalId],
    outputs: &[SignalId],
    model: &mut Model,
    root: Option<&std::path::Path>,
) -> CoreResult<()> {
    if let Some(entry) = element_stats(el, inputs.len()) {
        model.add_stats(entry);
    }
    if let Some(result) = peripherals::instantiate_peripheral(el, inputs, outputs, model) {
        return result;
    }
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
            model.set_show_in_graph(out, a.bool_or("addValueToGraph", true));
            if def_z || is_high_z {
                // Java `In`: bidirectional output reads back the pin via the
                // extra input added for `Pin.Direction.both` pins.
                if let Some(reader) = inputs.first().copied()
                    && let Some(r) = model.inputs.iter_mut().rev().find(|r| r.id == out)
                {
                    r.reader = Some(reader);
                }
            }
            Ok(())
        }
        "Out" | "LED" => {
            let label = a.label();
            if !label.trim().is_empty() {
                model.add_output(inputs[0], &label, pin_attr());
                model.set_show_in_graph(inputs[0], a.bool_or("addValueToGraph", true));
            }
            Ok(())
        }
        "PolarityAwareLED" => {
            check_bits(&model.signals[inputs[0]], 1)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            let label = a.label();
            if !label.trim().is_empty() {
                model.add_output(inputs[0], &label, None);
            }
            Ok(())
        }
        "RGBLED" => {
            let bits = a.bits();
            for &i in inputs {
                check_bits(&model.signals[i], bits)?;
            }
            Ok(())
        }
        "Button" | "ButtonLED" => {
            let out = outputs[0];
            let invert = a.bool_or("activeLow", false);
            {
                let s = &mut model.signals[out];
                s.value = u64::from(invert);
                s.high_z = 0;
            }
            if el.element_name == "ButtonLED" {
                check_bits(&model.signals[inputs[0]], 1)?;
            }
            let label = a.label();
            if !label.trim().is_empty() {
                model.register_signal(out, &label, SignalSetter::None);
                model.set_show_in_graph(out, a.bool_or("addValueToGraph", true));
            }
            if a.bool_or("mapToKey", false) {
                model.add_button_key(label.trim(), out);
            }
            Ok(())
        }
        "DipSwitch" => {
            let out = outputs[0];
            let s = &mut model.signals[out];
            s.value = u64::from(a.bool_or("dipDefault", false));
            s.high_z = 0;
            Ok(())
        }
        "Seven-Seg" => {
            for &i in inputs {
                check_bits(&model.signals[i], 1)?;
            }
            let label = a.label();
            if !label.trim().is_empty() {
                model.add_output(inputs[0], &label, None);
            }
            Ok(())
        }
        "Seven-Seg-Hex" => {
            check_bits(&model.signals[inputs[0]], 4)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            let label = a.label();
            if !label.trim().is_empty() {
                model.add_output(inputs[0], &label, None);
            }
            Ok(())
        }
        "SixteenSeg" => {
            check_bits(&model.signals[inputs[0]], 16)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            let label = a.label();
            if !label.trim().is_empty() {
                model.add_output(inputs[0], &label, None);
            }
            Ok(())
        }
        "BitCount" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(
                &model.signals[outputs[0]],
                digital_core::bits::bin_ln2(bits as u64),
            )?;
            let node = BitCountNode {
                input: inputs[0],
                out: outputs[0],
                value: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "LightBulb" => {
            check_bits(&model.signals[inputs[0]], 1)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            Ok(())
        }
        "External" | "ExternalFile" => {
            crate::external::instantiate_external(el, inputs, outputs, model, root)
        }
        "AsyncSeq" => {
            let run = a.bool_or("runRealTime", false);
            let freq = if run {
                a.int_or("Frequency", 1).max(1) as u32
            } else {
                0
            };
            model.set_async_infos(AsyncInfo {
                frequency: freq,
                run_real_time: run,
            });
            Ok(())
        }
        "NotConnected" => {
            let out = outputs[0];
            let s = &mut model.signals[out];
            s.value = 0;
            s.high_z = s.mask;
            s.is_constant = true;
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
            s.is_constant = true;
            Ok(())
        }
        "VDD" => {
            let out = outputs[0];
            let bits = a.bits();
            let s = &mut model.signals[out];
            s.value = mask(bits);
            s.high_z = 0;
            s.is_constant = true;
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
        "Add" | "Sub" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            let node = AddNode {
                is_sub: el.element_name == "Sub",
                bits,
                a_in: inputs[0],
                b_in: inputs[1],
                ci_in: inputs[2],
                sum: outputs[0],
                c_out: outputs[1],
                a_val: 0,
                b_val: 0,
                c_val: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Mul" => {
            let bits = a.bits();
            if bits > 32 {
                return Err(CoreError::new(format!(
                    "Only 32 bits allowed, but {bits} bits found!"
                )));
            }
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            let node = MulNode {
                bits,
                signed: a.bool_or("Signed", false),
                a_in: inputs[0],
                b_in: inputs[1],
                out: outputs[0],
                a_val: 0,
                b_val: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Div" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            let node = DivNode {
                bits,
                signed: a.bool_or("Signed", false),
                remainder_positive: a.bool_or("remainderPositive", true),
                a_in: inputs[0],
                b_in: inputs[1],
                q_out: outputs[0],
                r_out: outputs[1],
                a_val: 0,
                b_val: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "BarrelShifter" => {
            let bits = a.bits();
            let signed = a.bool_or("barrelSigned", false);
            let shift_bits = digital_core::bits::bin_ln2(bits as u64) + u32::from(signed);
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], shift_bits)?;
            let mode = match a.string_or("barrelShifterMode", "logical").as_str() {
                "rotate" => BarrelMode::Rotate,
                "arithmetic" => BarrelMode::Arithmetic,
                _ => BarrelMode::Logical,
            };
            let node = BarrelShifterNode {
                bits,
                shift_bits,
                signed,
                right: a.string_or("direction", "left") == "right",
                mode,
                in_sig: inputs[0],
                shift_sig: inputs[1],
                out: outputs[0],
                in_val: 0,
                shift_val: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Neg" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            let node = NegNode {
                input: inputs[0],
                out: outputs[0],
                value: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Reset" => {
            let out = outputs[0];
            let invert_out = a.bool_or("invertOutput", true);
            // Java Reset constructor: output.setBool(!invOut); registerNodes
            // adds the element to `Model.resets`; clearReset sets `invOut`.
            model.signals[out].value = u64::from(!invert_out);
            model.signals[out].high_z = 0;
            model.add_reset(out, invert_out);
            Ok(())
        }
        "Comparator" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            let node = ComparatorNode {
                signed: a.bool_or("Signed", false),
                bits,
                a_in: inputs[0],
                b_in: inputs[1],
                gt: outputs[0],
                eq: outputs[1],
                lt: outputs[2],
                a_val: 0,
                b_val: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "BitExtender" => {
            let in_bits = a.int_or("inputBits", 8).clamp(0, 64) as u32;
            let out_bits = a.int_or("outputBits", 16).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], in_bits)?;
            if in_bits >= out_bits {
                return Err(CoreError::new(
                    "There must be more input bits than output bits!",
                ));
            }
            let node = BitExtenderNode {
                in_sig: inputs[0],
                out_sig: outputs[0],
                in_bits,
                cached: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Multiplexer" => {
            let bits = a.bits();
            let selector_bits = a.int_or("Selector Bits", 1).clamp(0, 8) as u32;
            let data_count = 1usize << selector_bits;
            if inputs.len() - 1 != data_count {
                return Err(CoreError::new(
                    "Number of inputs does not match selector bit count",
                ));
            }
            check_bits(&model.signals[inputs[0]], selector_bits)?;
            for &d in &inputs[1..] {
                check_bits(&model.signals[d], bits)?;
            }
            let node = MuxNode {
                sel: inputs[0],
                data: inputs[1..].to_vec(),
                out: outputs[0],
                cached: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Demultiplexer" => {
            let bits = a.bits();
            let selector_bits = a.int_or("Selector Bits", 1).clamp(0, 8) as u32;
            let count = 1usize << selector_bits;
            check_bits(&model.signals[inputs[0]], selector_bits)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            if outputs.len() != count {
                return Err(CoreError::new(
                    "Number of outputs does not match selector bit count",
                ));
            }
            let default_val = a.int_or("Default", 0) as u64;
            for &o in outputs {
                let m = model.signals[o].mask;
                model.signals[o].value = default_val & m;
                model.signals[o].high_z = 0;
            }
            let node = DemuxNode {
                decoder: false,
                sel: inputs[0],
                input: Some(inputs[1]),
                outs: outputs.to_vec(),
                default_val,
                old_sel: 0,
                sel_val: 0,
                value: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Decoder" => {
            let selector_bits = a.int_or("Selector Bits", 1).clamp(0, 8) as u32;
            let count = 1usize << selector_bits;
            check_bits(&model.signals[inputs[0]], selector_bits)?;
            if outputs.len() != count {
                return Err(CoreError::new(
                    "Number of outputs does not match selector bit count",
                ));
            }
            let node = DemuxNode {
                decoder: true,
                sel: inputs[0],
                input: None,
                outs: outputs.to_vec(),
                default_val: 0,
                old_sel: 0,
                sel_val: 0,
                value: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Driver" | "DriverInvSel" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            {
                let s = &mut model.signals[outputs[0]];
                s.value = 0;
                s.high_z = s.mask;
            }
            let node = DriverNode {
                input: inputs[0],
                sel: inputs[1],
                out: outputs[0],
                invert_out: a.bool_or("invertDriverOutput", false),
                inv_sel: el.element_name == "DriverInvSel",
                value: 0,
                sel_val: false,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Delay" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            let dt = a.int_or("delayTime", 1);
            let delay = if dt < 1 { 1 } else { dt as usize };
            let node = DelayNode {
                input: inputs[0],
                out: outputs[0],
                delay,
                buffer: vec![0u64; delay],
                pos: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "D_FF" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            let default = a.int_or("Default", 0) as u64;
            {
                let m0 = model.signals[outputs[0]].mask;
                let m1 = model.signals[outputs[1]].mask;
                model.signals[outputs[0]].value = default & m0;
                model.signals[outputs[0]].high_z = 0;
                model.signals[outputs[1]].value = (!default) & m1;
                model.signals[outputs[1]].high_z = 0;
            }
            let node = DffNode {
                d: inputs[0],
                clk: inputs[1],
                q: outputs[0],
                qn: outputs[1],
                value: default,
                last_clock: false,
                async_set: None,
                async_clr: None,
            };
            let nid = model.add_node(&inputs[1..2], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "D_FF_AS" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], 1)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            check_bits(&model.signals[inputs[3]], 1)?;
            let default = a.int_or("Default", 0) as u64;
            {
                let m0 = model.signals[outputs[0]].mask;
                let m1 = model.signals[outputs[1]].mask;
                model.signals[outputs[0]].value = default & m0;
                model.signals[outputs[0]].high_z = 0;
                model.signals[outputs[1]].value = (!default) & m1;
                model.signals[outputs[1]].high_z = 0;
            }
            let node = DffNode {
                d: inputs[1],
                clk: inputs[2],
                q: outputs[0],
                qn: outputs[1],
                value: default,
                last_clock: false,
                async_set: Some(inputs[0]),
                async_clr: Some(inputs[3]),
            };
            let nid = model.add_node(&[inputs[0], inputs[2], inputs[3]], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "JK_FF" => {
            check_bits(&model.signals[inputs[0]], 1)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            let out = a.int_or("Default", 0) > 0;
            model.signals[outputs[0]].value = out as u64;
            model.signals[outputs[0]].high_z = 0;
            model.signals[outputs[1]].value = (!out) as u64;
            model.signals[outputs[1]].high_z = 0;
            let node = FfBitNode {
                inputs: FfBitInputs::Jk {
                    j: inputs[0],
                    k: inputs[2],
                },
                clk: inputs[1],
                q: outputs[0],
                qn: outputs[1],
                out,
                last_clock: false,
                async_set: None,
                async_clr: None,
            };
            let nid = model.add_node(&inputs[1..2], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "RS_FF" => {
            for &i in inputs {
                check_bits(&model.signals[i], 1)?;
            }
            let out = a.int_or("Default", 0) > 0;
            {
                let s0 = &mut model.signals[outputs[0]];
                s0.value = u64::from(out);
                s0.high_z = 0;
            }
            {
                let s1 = &mut model.signals[outputs[1]];
                s1.value = u64::from(!out);
                s1.high_z = 0;
            }
            let node = RsFfNode {
                s: inputs[0],
                clk: inputs[1],
                r: inputs[2],
                q: outputs[0],
                qn: outputs[1],
                out,
                last_clock: false,
            };
            let nid = model.add_node(&inputs[1..2], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "RS_FF_AS" => {
            for &i in inputs {
                check_bits(&model.signals[i], 1)?;
            }
            let out = a.int_or("Default", 0) > 0;
            {
                let s0 = &mut model.signals[outputs[0]];
                s0.value = u64::from(out);
                s0.high_z = 0;
            }
            {
                let s1 = &mut model.signals[outputs[1]];
                s1.value = u64::from(!out);
                s1.high_z = 0;
            }
            let node = RsFfAsyncNode {
                s: inputs[0],
                r: inputs[1],
                q: outputs[0],
                qn: outputs[1],
                q_val: out,
                qn_val: !out,
            };
            let nid = model.add_node(&inputs[0..2], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "T_FF" => {
            let with_enable = a.bool_or("withEnable", true);
            let (toggle_inputs, clk) = if with_enable {
                check_bits(&model.signals[inputs[0]], 1)?;
                check_bits(&model.signals[inputs[1]], 1)?;
                (
                    FfBitInputs::Toggle {
                        enable: Some(inputs[0]),
                    },
                    inputs[1],
                )
            } else {
                check_bits(&model.signals[inputs[0]], 1)?;
                (FfBitInputs::Toggle { enable: None }, inputs[0])
            };
            let out = a.int_or("Default", 0) > 0;
            model.signals[outputs[0]].value = out as u64;
            model.signals[outputs[0]].high_z = 0;
            model.signals[outputs[1]].value = (!out) as u64;
            model.signals[outputs[1]].high_z = 0;
            let node = FfBitNode {
                inputs: toggle_inputs,
                clk,
                q: outputs[0],
                qn: outputs[1],
                out,
                last_clock: false,
                async_set: None,
                async_clr: None,
            };
            let nid = model.add_node(&[clk], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "Counter" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], 1)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            let node = CounterNode {
                en: inputs[0],
                clk: inputs[1],
                clr: inputs[2],
                out: outputs[0],
                ovf: outputs[1],
                max_value: mask(bits),
                counter: 0,
                last_clock: false,
                ovf_out: false,
            };
            let nid = model.add_node(&inputs[0..2], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "ROM" => {
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], addr_bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            {
                let s = &mut model.signals[outputs[0]];
                s.value = 0;
                s.high_z = s.mask;
            }
            let data = parse_data_field(a.get("Data"))?;
            let node = RomNode {
                addr: inputs[0],
                sel: inputs[1],
                out: outputs[0],
                data,
                addr_val: 0,
                sel_val: false,
                is_program_memory: attr_is_program_memory(a),
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "ROMDualPort" => {
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], addr_bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], addr_bits)?;
            check_bits(&model.signals[inputs[3]], 1)?;
            for &o in &outputs[..2] {
                let s = &mut model.signals[o];
                s.value = 0;
                s.high_z = s.mask;
            }
            let data = parse_data_field(a.get("Data"))?;
            let node = RomDualPortNode {
                addr1: inputs[0],
                sel1: inputs[1],
                addr2: inputs[2],
                sel2: inputs[3],
                out1: outputs[0],
                out2: outputs[1],
                data,
                addr1_val: 0,
                sel1_val: false,
                addr2_val: 0,
                sel2_val: false,
                is_program_memory: attr_is_program_memory(a),
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "JK_FF_AS" => {
            for &i in inputs {
                check_bits(&model.signals[i], 1)?;
            }
            let out = a.int_or("Default", 0) > 0;
            {
                let s0 = &mut model.signals[outputs[0]];
                s0.value = u64::from(out);
                s0.high_z = 0;
            }
            {
                let s1 = &mut model.signals[outputs[1]];
                s1.value = u64::from(!out);
                s1.high_z = 0;
            }
            let node = FfBitNode {
                inputs: FfBitInputs::Jk {
                    j: inputs[1],
                    k: inputs[3],
                },
                clk: inputs[2],
                q: outputs[0],
                qn: outputs[1],
                out,
                last_clock: false,
                async_set: Some(inputs[0]),
                async_clr: Some(inputs[4]),
            };
            let nid = model.add_node(&[inputs[0], inputs[2], inputs[4]], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "CounterPreset" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], 1)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            check_bits(&model.signals[inputs[3]], bits)?;
            check_bits(&model.signals[inputs[4]], 1)?;
            check_bits(&model.signals[inputs[5]], 1)?;
            let mask_bits = mask(bits);
            let mut max_value = (a.int_or("maxValue", 0) as u64) & mask_bits;
            if max_value == 0 {
                max_value = mask_bits;
            }
            let node = CounterPresetNode {
                en: inputs[0],
                clk: inputs[1],
                dir: inputs[2],
                data_in: inputs[3],
                ld: inputs[4],
                clr: inputs[5],
                out: outputs[0],
                ovf: outputs[1],
                max_value,
                counter: 0,
                last_clock: false,
                ovf_out: false,
            };
            let nid = model.add_node(&inputs[0..3], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "LookUpTable" => {
            for &i in inputs {
                check_bits(&model.signals[i], 1)?;
            }
            let data = parse_data_field(a.get("Data"))?;
            let node = LookUpTableNode {
                inputs: inputs.to_vec(),
                out: outputs[0],
                data,
                value: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "BitSelector" => {
            // Pin order follows Java `BitSelShape`: `sel`, `in`, `out`.
            let sel_bits = a.int_or("Selector Bits", 1).clamp(1, 8) as u32;
            let data_bits = 1u32 << sel_bits;
            check_bits(&model.signals[inputs[0]], sel_bits)?;
            check_bits(&model.signals[inputs[1]], data_bits)?;
            let node = BitSelectorNode {
                input: inputs[1],
                sel: inputs[0],
                out: outputs[0],
                value: 0,
                sel_val: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "PriorityEncoder" => {
            let sel_bits = a.int_or("Selector Bits", 1).clamp(1, 8) as u32;
            let n = 1usize << sel_bits;
            if inputs.len() != n {
                return Err(CoreError::new("PriorityEncoder has an invalid pin count"));
            }
            for &i in inputs {
                check_bits(&model.signals[i], 1)?;
            }
            let node = PriorityEncoderNode {
                inputs: inputs.to_vec(),
                num: outputs[0],
                any: outputs[1],
                sel: 0,
                any_val: false,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Probe" => {
            let label = a.label();
            if label.trim().is_empty() {
                return Ok(());
            }
            let mode = a.string("probeMode").trim().to_ascii_uppercase();
            let show_in_graph = a.bool_or("addValueToGraph", true);
            if mode.is_empty() || mode == "VALUE" {
                model.add_test_output(inputs[0], &label, None);
                model.set_show_in_graph(inputs[0], show_in_graph);
            } else {
                let m = match mode.as_str() {
                    "UP" => 1,
                    "DOWN" => 2,
                    _ => 3,
                };
                let cnt = model.new_signal("probe", 64);
                model.add_test_output(cnt, &label, None);
                model.set_show_in_graph(cnt, show_in_graph);
                let last = model.signals[inputs[0]].get_bool();
                let node = ProbeNode {
                    input: inputs[0],
                    out: cnt,
                    mode: m,
                    last,
                    counter: 0,
                };
                model.add_node(inputs, Box::new(node));
            }
            Ok(())
        }
        "RAMAsync" => {
            let bits = a.bits();
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], addr_bits)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            let node = RamAsyncNode {
                addr: inputs[0],
                data_in: inputs[1],
                we: inputs[2],
                out: outputs[0],
                out_val: 0,
                memory: Vec::new(),
                label: a.label(),
                is_program_memory: attr_is_program_memory(a),
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "BlockRAMDualPort" => {
            let bits = a.bits();
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], addr_bits)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            check_bits(&model.signals[inputs[3]], 1)?;
            let node = BlockRamDualPortNode {
                addr: inputs[0],
                din: inputs[1],
                str_in: inputs[2],
                clk: inputs[3],
                out: outputs[0],
                memory: Vec::new(),
                last_clk: false,
                out_val: 0,
                label: a.label(),
                is_program_memory: attr_is_program_memory(a),
            };
            model.add_node(&inputs[3..4], Box::new(node));
            Ok(())
        }
        "RAMDualAccess" => {
            let bits = a.bits();
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], 1)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            check_bits(&model.signals[inputs[3]], addr_bits)?;
            check_bits(&model.signals[inputs[4]], bits)?;
            check_bits(&model.signals[inputs[5]], addr_bits)?;
            {
                let s = &mut model.signals[outputs[0]];
                s.value = 0;
                s.high_z = s.mask;
            }
            let node = RamDualAccessNode {
                str_in: inputs[0],
                clk: inputs[1],
                ld: inputs[2],
                addr1: inputs[3],
                data1: inputs[4],
                addr2: inputs[5],
                out1: outputs[0],
                out2: outputs[1],
                memory: Vec::new(),
                cur_addr1: 0,
                cur_addr2: 0,
                last_clk: false,
                ld_val: false,
                label: a.label(),
                is_program_memory: attr_is_program_memory(a),
            };
            model.add_node(
                &[inputs[1], inputs[2], inputs[3], inputs[5]],
                Box::new(node),
            );
            Ok(())
        }
        "RegisterFile" => {
            let bits = a.bits();
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], addr_bits)?;
            check_bits(&model.signals[inputs[3]], 1)?;
            check_bits(&model.signals[inputs[4]], addr_bits)?;
            check_bits(&model.signals[inputs[5]], addr_bits)?;
            let node = RegisterFileNode {
                din: inputs[0],
                we: inputs[1],
                rw: inputs[2],
                clk: inputs[3],
                ra: inputs[4],
                rb: inputs[5],
                da: outputs[0],
                db: outputs[1],
                memory: Vec::new(),
                last_clk: false,
                val_a: 0,
                val_b: 0,
                label: a.label(),
            };
            model.add_node(&[inputs[3], inputs[4], inputs[5]], Box::new(node));
            Ok(())
        }
        "PRNG" => {
            let bits = a.bits();
            let mask_bits = mask(bits);
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            check_bits(&model.signals[inputs[3]], 1)?;
            let mut rng = JavaRandom::from_seed(1);
            let value = (rng.next_long() as u64) & mask_bits;
            {
                let s = &mut model.signals[outputs[0]];
                s.value = value;
                s.high_z = 0;
            }
            let node = PrngNode {
                s: inputs[0],
                se: inputs[1],
                ne: inputs[2],
                c: inputs[3],
                r: outputs[0],
                mask: mask_bits,
                value,
                rng,
                last_c: false,
            };
            model.add_node(&inputs[3..4], Box::new(node));
            Ok(())
        }
        "PinControl" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], bits)?;
            {
                let s = &mut model.signals[outputs[1]];
                s.value = 0;
                s.high_z = s.mask;
            }
            let node = PinControlNode {
                wr: inputs[0],
                oe: inputs[1],
                pin_in: inputs[2],
                rd: outputs[0],
                pin_out: outputs[1],
                mask: mask(bits),
                wr_val: 0,
                oe_val: false,
                rd_val: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Monoflop" => {
            // Deferred: created after all clocks are registered (builder).
            Ok(())
        }
        "Register" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            let node = RegisterNode {
                d: inputs[0],
                clk: inputs[1],
                en: inputs[2],
                q: outputs[0],
                value: 0,
                last_clock: false,
            };
            let nid = model.add_node(&inputs[1..2], Box::new(node));
            if a.bool_or("valueIsProbe", false) {
                model.add_probe_signal(outputs[0], &a.label(), nid, None);
            }
            Ok(())
        }
        "Break" => {
            check_bits(&model.signals[inputs[0]], 1)?;
            Ok(())
        }
        "Stop" => {
            check_bits(&model.signals[inputs[0]], 1)?;
            let node = StopNode { input: inputs[0] };
            model.add_node(&inputs[0..1], Box::new(node));
            Ok(())
        }
        "ScopeTrigger" => {
            check_bits(&model.signals[inputs[0]], 1)?;
            let trigger = a.string_or("trigger", "both").trim().to_ascii_lowercase();
            let handle = ScopeTriggerHandle::new(a.label(), trigger.clone());
            let mode = match trigger.as_str() {
                "rising" => TriggerEdge::Rising,
                "falling" => TriggerEdge::Falling,
                _ => TriggerEdge::Both,
            };
            model.add_scope_trigger(handle.clone());
            let node = ScopeTriggerNode {
                clock: inputs[0],
                last_clock: false,
                mode,
                handle,
            };
            model.add_node(&inputs[0..1], Box::new(node));
            Ok(())
        }
        "Data" => Ok(()),
        "DiodeForward" | "DiodeBackward" => {
            check_bits(&model.signals[inputs[0]], 1)?;
            {
                let s = &mut model.signals[outputs[0]];
                s.value = 0;
                s.high_z = s.mask;
            }
            let node = DiodeNode {
                input: inputs[0],
                out: outputs[0],
                backward: el.element_name == "DiodeBackward",
                blown: a.bool_or("Blown", false),
                cached: (0, 0),
            };
            model.add_node(&inputs[0..1], Box::new(node));
            Ok(())
        }
        "PowerSupply" => {
            check_bits(&model.signals[inputs[0]], 1)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            let node = PowerSupplyNode {
                vcc: inputs[0],
                gnd: inputs[1],
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "RAMDualPort" | "EEPROMDualPort" => {
            let bits = a.bits();
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], addr_bits)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            check_bits(&model.signals[inputs[3]], 1)?;
            check_bits(&model.signals[inputs[4]], 1)?;
            {
                let s = &mut model.signals[outputs[0]];
                s.value = 0;
                s.high_z = s.mask;
            }
            let memory = if el.element_name == "EEPROMDualPort" {
                parse_data_field(a.get("Data"))?
            } else {
                Vec::new()
            };
            let node = RamDualPortNode {
                addr: inputs[0],
                din: inputs[1],
                str_in: inputs[2],
                clk: inputs[3],
                ld_in: inputs[4],
                out: outputs[0],
                memory,
                mem_addr: 0,
                last_clk: false,
                ld: false,
                label: a.label(),
                is_program_memory: attr_is_program_memory(a),
            };
            model.add_node(&[inputs[0], inputs[3], inputs[4]], Box::new(node));
            Ok(())
        }
        "RAMSinglePortSel" => {
            let bits = a.bits();
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], addr_bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            check_bits(&model.signals[inputs[3]], 1)?;
            check_bits(&model.signals[inputs[4]], bits)?;
            {
                let s = &mut model.signals[outputs[0]];
                s.value = 0;
                s.high_z = s.mask;
            }
            let node = RamSinglePortSelNode {
                addr: inputs[0],
                cs: inputs[1],
                we: inputs[2],
                oe: inputs[3],
                data_in: inputs[4],
                out: outputs[0],
                memory: Vec::new(),
                mem_addr: 0,
                cs_val: false,
                oe_val: false,
                we_val: false,
                label: a.label(),
                is_program_memory: attr_is_program_memory(a),
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "RAMSinglePort" => {
            // Java RAMSinglePort extends RAMDualPort: pins A, str, C, ld and a
            // bidirectional D output (the 5th input is the read-back net).
            let bits = a.bits();
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], addr_bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            check_bits(&model.signals[inputs[3]], 1)?;
            check_bits(&model.signals[inputs[4]], bits)?;
            {
                let s = &mut model.signals[outputs[0]];
                s.value = 0;
                s.high_z = s.mask;
            }
            let node = RamDualPortNode {
                addr: inputs[0],
                din: inputs[4],
                str_in: inputs[1],
                clk: inputs[2],
                ld_in: inputs[3],
                out: outputs[0],
                memory: Vec::new(),
                mem_addr: 0,
                last_clk: false,
                ld: false,
                label: a.label(),
                is_program_memory: attr_is_program_memory(a),
            };
            model.add_node(&[inputs[0], inputs[2], inputs[3]], Box::new(node));
            Ok(())
        }
        "EEPROM" => {
            let bits = a.bits();
            let addr_bits = a.int_or("AddrBits", 2).clamp(0, 64) as u32;
            check_bits(&model.signals[inputs[0]], addr_bits)?;
            check_bits(&model.signals[inputs[1]], 1)?;
            check_bits(&model.signals[inputs[2]], 1)?;
            check_bits(&model.signals[inputs[3]], 1)?;
            check_bits(&model.signals[inputs[4]], bits)?;
            {
                let s = &mut model.signals[outputs[0]];
                s.value = 0;
                s.high_z = s.mask;
            }
            let memory = parse_data_field(a.get("Data"))?;
            let node = EepromNode {
                addr: inputs[0],
                cs: inputs[1],
                we: inputs[2],
                oe: inputs[3],
                data_in: inputs[4],
                out: outputs[0],
                memory,
                read_addr: 0,
                write_addr: 0,
                cs_val: false,
                oe_val: false,
                we_val: false,
                last_write: false,
                label: a.label(),
                is_program_memory: attr_is_program_memory(a),
            };
            model.add_node(&inputs[0..4], Box::new(node));
            Ok(())
        }
        "BusSplitter" => {
            let bits = a.bits();
            check_bits(&model.signals[inputs[0]], 1)?;
            check_bits(&model.signals[inputs[1]], bits)?;
            for &i in &inputs[2..] {
                check_bits(&model.signals[i], 1)?;
            }
            for &o in outputs {
                let s = &mut model.signals[o];
                s.value = 0;
                s.high_z = s.mask;
            }
            let node = BusSplitterNode {
                oe: inputs[0],
                common_in: inputs[1],
                ins: inputs[2..].to_vec(),
                common_out: outputs[0],
                outs: outputs[1..].to_vec(),
                oe_val: false,
                common_d: 0,
                common_z: 0,
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
        "Splitter" => {
            let in_def = a.string_or("Input Splitting", "4,4");
            let out_def = a.string_or("Output Splitting", "8");
            let in_ports = parse_splitter_ports(&in_def).map_err(CoreError::new)?;
            let out_ports = parse_splitter_ports(&out_def).map_err(CoreError::new)?;
            check_splitter_input_consistency(&in_ports)?;
            if splitter_bits(&in_ports) < splitter_bits(&out_ports) {
                return Err(CoreError::new("Bit count of splitter is not matching"));
            }
            for (i, p) in in_ports.iter().enumerate() {
                if model.signals[inputs[i]].bits as i64 != p.bits {
                    return Err(CoreError::new("Bit count of splitter is not matching"));
                }
            }
            let node = SplitterNode {
                inputs: in_ports,
                outputs: out_ports,
                in_sigs: inputs.to_vec(),
                out_sigs: outputs.to_vec(),
                cached: Vec::new(),
            };
            model.add_node(inputs, Box::new(node));
            Ok(())
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn async_seq(attrs: Attrs) -> Model {
        let el = DigElement {
            element_name: "AsyncSeq".to_string(),
            attributes: attrs,
            pos: (0, 0),
        };
        let mut model = Model::new();
        instantiate(&el, &[], &[], &mut model).unwrap();
        model
    }

    #[test]
    fn async_seq_reads_frequency_and_run_real_time() {
        let mut attrs = Attrs::new();
        attrs.insert("runRealTime", AttrValue::text("true"));
        attrs.insert("Frequency", AttrValue::text("500"));
        let model = async_seq(attrs);
        assert_eq!(
            model.async_infos(),
            Some(&AsyncInfo {
                frequency: 500,
                run_real_time: true
            })
        );
        assert!(model.has_async_clock());
        assert_eq!(model.async_frequency(), 500);
    }

    #[test]
    fn async_seq_without_real_time_has_zero_frequency() {
        let mut attrs = Attrs::new();
        attrs.insert("runRealTime", AttrValue::text("false"));
        attrs.insert("Frequency", AttrValue::text("500"));
        let model = async_seq(attrs);
        assert_eq!(
            model.async_infos(),
            Some(&AsyncInfo {
                frequency: 0,
                run_real_time: false
            })
        );
        assert!(!model.has_async_clock());
    }

    #[test]
    fn async_seq_clamps_frequency_to_at_least_one() {
        let mut attrs = Attrs::new();
        attrs.insert("runRealTime", AttrValue::text("true"));
        attrs.insert("Frequency", AttrValue::text("0"));
        let model = async_seq(attrs);
        assert_eq!(model.async_frequency(), 1);
        assert!(model.has_async_clock());
    }

    #[test]
    fn async_seq_defaults_to_disabled() {
        let model = async_seq(Attrs::new());
        assert_eq!(
            model.async_infos(),
            Some(&AsyncInfo {
                frequency: 0,
                run_real_time: false
            })
        );
    }
}
