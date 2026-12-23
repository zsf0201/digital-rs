//! Dynamic resolution of nets connected by switches and pass transistors.
//!
//! Port of the Java switch model (`PlainSwitch`, `Switch`, `NFET`, `PFET`,
//! `FGNFET`, `FGPFET`, `TransGate`, `Fuse`, `DataBus`, `BusModelStateObserver`):
//! every net that touches a switch terminal is a weakly resolved bus; closed
//! bidirectional switches merge the nets they connect, while unidirectional
//! FETs copy the resolved value of their first terminal to the second one.
//! Burn conditions (conflicting drivers) and pull-resistor conflicts are
//! reported once the model is stable, like the Java `STEP` event checks.

use digital_core::model::{CoreError, CoreResult, Model, Node, Pull, Signal, SignalId, WriteCtx};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitchKind {
    Nfet,
    Pfet,
    FgNfet {
        programmed: bool,
    },
    FgPfet {
        programmed: bool,
    },
    TransGate,
    Static {
        closed: bool,
    },
    /// `Switch` with `switchActsAsInput`: closed while the input is high.
    SwitchInput,
    /// `Relay` / `RelayDT` contacts: closed when the coil inputs differ
    /// (or inverted by `relayNormallyClosed`), open when an input is high-Z.
    Relay {
        invers: bool,
    },
}

#[derive(Clone, Debug)]
pub struct SwitchSpec {
    pub kind: SwitchKind,
    pub controls: Vec<SignalId>,
    /// First terminal net index (the source side of unidirectional FETs).
    pub left: usize,
    /// Second terminal net index (the driven side of unidirectional FETs).
    pub right: usize,
    pub unidirectional: bool,
}

#[derive(Clone, Debug)]
pub struct SwitchNetDef {
    pub bits: u32,
    pub pull: Pull,
    pub out: SignalId,
    pub drivers: Vec<SignalId>,
}

struct SwitchState {
    spec: SwitchSpec,
    /// Persisted closed state (TransGate keeps its state when controls are equal).
    state: bool,
}

/// One node per connected group of switch-touched nets.
pub struct SwitchNetworkNode {
    nets: Vec<SwitchNetDef>,
    switches: Vec<SwitchState>,
    driver_cache: Vec<Vec<(u64, u64)>>,
    ctrl_cache: Vec<Vec<(u64, u64)>>,
    out_cache: Vec<(u64, u64)>,
    pending_errors: Vec<String>,
}

impl SwitchNetworkNode {
    pub fn new(nets: Vec<SwitchNetDef>, switches: Vec<SwitchSpec>) -> Self {
        let switches = switches
            .into_iter()
            .map(|spec| SwitchState { spec, state: false })
            .collect();
        SwitchNetworkNode {
            nets,
            switches,
            driver_cache: Vec::new(),
            ctrl_cache: Vec::new(),
            out_cache: Vec::new(),
            pending_errors: Vec::new(),
        }
    }

    /// Adds this network to the model and subscribes it to every driver,
    /// control input and resolved net signal.
    pub fn register(self, model: &mut Model) {
        let mut observed: Vec<SignalId> = Vec::new();
        for n in &self.nets {
            for &d in &n.drivers {
                if !observed.contains(&d) {
                    observed.push(d);
                }
            }
            if !observed.contains(&n.out) {
                observed.push(n.out);
            }
        }
        for sw in &self.switches {
            for &c in &sw.spec.controls {
                if !observed.contains(&c) {
                    observed.push(c);
                }
            }
        }
        model.add_node(&observed, Box::new(self));
    }
}

fn uf_find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

impl Node for SwitchNetworkNode {
    fn read(&mut self, signals: &[Signal]) -> CoreResult<()> {
        {
            let dcs = &mut self.driver_cache;
            dcs.clear();
            for n in &self.nets {
                let mut v = Vec::with_capacity(n.drivers.len());
                for &id in &n.drivers {
                    let s = &signals[id];
                    v.push((s.value, s.high_z));
                }
                dcs.push(v);
            }
        }
        {
            let ccs = &mut self.ctrl_cache;
            ccs.clear();
            for sw in &self.switches {
                let mut v = Vec::with_capacity(sw.spec.controls.len());
                for &id in &sw.spec.controls {
                    let s = &signals[id];
                    v.push((s.value, s.high_z));
                }
                ccs.push(v);
            }
        }
        {
            let oc = &mut self.out_cache;
            oc.clear();
            for n in &self.nets {
                let s = &signals[n.out];
                oc.push((s.value, s.high_z));
            }
        }
        Ok(())
    }

    fn write(&mut self, signals: &mut [Signal], ctx: &mut WriteCtx) -> CoreResult<()> {
        let mut errors: Vec<String> = Vec::new();
        let n_nets = self.nets.len();

        // 1. determine the closed state of every switch
        let mut closed = vec![false; self.switches.len()];
        for (i, sw) in self.switches.iter_mut().enumerate() {
            let ctrl = &self.ctrl_cache[i];
            let state = match sw.spec.kind {
                SwitchKind::Nfet => {
                    let (v, hz) = ctrl[0];
                    hz == 0 && v != 0
                }
                SwitchKind::Pfet => {
                    let (v, hz) = ctrl[0];
                    hz == 0 && v == 0
                }
                SwitchKind::FgNfet { programmed } => {
                    let (v, hz) = ctrl[0];
                    !programmed && hz == 0 && v != 0
                }
                SwitchKind::FgPfet { programmed } => {
                    let (v, hz) = ctrl[0];
                    !programmed && hz == 0 && v == 0
                }
                SwitchKind::TransGate => {
                    let (sv, shz) = ctrl[0];
                    let (nv, nhz) = ctrl[1];
                    if shz != 0 || nhz != 0 {
                        sw.state = false;
                    } else {
                        let sb = sv != 0;
                        let nb = nv != 0;
                        if sb != nb {
                            sw.state = sb;
                        } else {
                            errors.push(
                                "The two control inputs of a transmission gate must be inverted!"
                                    .to_string(),
                            );
                        }
                    }
                    sw.state
                }
                SwitchKind::Static { closed } => closed,
                SwitchKind::SwitchInput => {
                    let (v, hz) = ctrl[0];
                    hz == 0 && v != 0
                }
                SwitchKind::Relay { invers } => {
                    let (v1, hz1) = ctrl[0];
                    let (v2, hz2) = ctrl[1];
                    if hz1 != 0 || hz2 != 0 {
                        invers
                    } else {
                        ((v1 != 0) ^ (v2 != 0)) ^ invers
                    }
                }
            };
            if !matches!(sw.spec.kind, SwitchKind::TransGate) {
                sw.state = state;
            }
            closed[i] = sw.state;
        }

        // 2. union bidirectional closed switches
        let mut parent: Vec<usize> = (0..n_nets).collect();
        for (i, sw) in self.switches.iter().enumerate() {
            if closed[i] && !sw.spec.unidirectional {
                let ra = uf_find(&mut parent, sw.spec.left);
                let rb = uf_find(&mut parent, sw.spec.right);
                if ra != rb {
                    parent[ra] = rb;
                }
            }
        }

        // 3. group member nets by root
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); n_nets];
        for m in 0..n_nets {
            let r = uf_find(&mut parent, m);
            groups[r].push(m);
        }

        // 4. resolve each group
        let mut results: Vec<(u64, u64)> = vec![(0, 0); n_nets];
        for members in groups.iter().filter(|g| !g.is_empty()) {
            let mut res = Pull::None;
            for &m in members {
                match self.nets[m].pull {
                    Pull::None => {}
                    other => {
                        if res == Pull::None {
                            res = other;
                        } else if res != other {
                            res = Pull::Both;
                        }
                    }
                }
            }
            if res == Pull::Both {
                errors.push(
                    "It is not allowed to connect a pull-up and pull-down resistor to the same net."
                        .to_string(),
                );
                for &m in members {
                    results[m] = (0, u64::MAX);
                }
                continue;
            }
            let mut drivers: Vec<(u64, u64)> = Vec::new();
            for &m in members {
                drivers.extend_from_slice(&self.driver_cache[m]);
            }
            for (si, sw) in self.switches.iter().enumerate() {
                if closed[si] && sw.spec.unidirectional && members.contains(&sw.spec.right) {
                    drivers.push(self.out_cache[sw.spec.left]);
                }
            }
            let mut value = 0u64;
            let mut highz = u64::MAX;
            for &(v, hz) in &drivers {
                value |= v;
                highz &= hz;
            }
            let mut burn = false;
            for &(v, hz) in &drivers {
                let both_define = !(highz | hz);
                if (value & both_define) != (v & both_define) {
                    burn = true;
                    break;
                }
            }
            let out = match res {
                Pull::PullUp => (value | highz, 0u64),
                Pull::PullDown => (value, 0u64),
                _ => (value, highz),
            };
            if burn {
                errors.push(
                    "More than one output is active on a wire, causing a short circuit."
                        .to_string(),
                );
            }
            for &m in members {
                results[m] = out;
            }
        }

        // 5. publish resolved net values
        for (m, &(v, hz)) in results.iter().enumerate() {
            let out_id = self.nets[m].out;
            ctx.set_raw(signals, out_id, v, hz)?;
        }
        self.pending_errors = errors;
        Ok(())
    }

    fn wants_stable_check(&self) -> bool {
        true
    }

    fn check_stable(&mut self) -> CoreResult<()> {
        if let Some(msg) = self.pending_errors.first() {
            return Err(CoreError::new(msg.clone()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_high_z_driver_yields_high_z() {
        let mut m = Model::new();
        let d = m.new_signal("d", 1);
        let out = m.new_signal("out", 1);
        let node = SwitchNetworkNode::new(
            vec![SwitchNetDef {
                bits: 1,
                pull: Pull::None,
                out,
                drivers: vec![d],
            }],
            vec![],
        );
        node.register(&mut m);
        m.drive(d, 0, 1).unwrap();
        m.init_noise(false);
        assert_eq!(m.signals[out].value, 0);
        assert_eq!(m.signals[out].high_z, 1);
    }
}
