//! Dependency, cycle and path-length analysis
//! (`analyse/DependencyAnalyser.java`, `analyse/CycleDetector.java`,
//! `analyse/PathLenAnalyser.java`).

use crate::error::AnalysisError;
use digital_components::ModelProbes;
use digital_components::pins::{PinDir, element_pins};
use digital_core::model::SignalId;
use digital_formats::CircuitData;
use std::collections::{HashMap, HashSet};

/// A signal-level dependency graph derived from a circuit and its model probes.
#[derive(Clone, Debug, Default)]
pub struct SignalGraph {
    /// signal id -> list of (dependent signal id, counted as a logic gate).
    edges: HashMap<SignalId, Vec<(SignalId, bool)>>,
}

fn is_wiring_element(name: &str) -> bool {
    matches!(
        name,
        "In" | "Out"
            | "Tunnel"
            | "Splitter"
            | "Clock"
            | "Const"
            | "Ground"
            | "VDD"
            | "PullUp"
            | "PullDown"
            | "Probe"
            | "LED"
            | "LightBulb"
            | "NotConnected"
            | "Testcase"
            | "TestCase"
            | "Text"
            | "Rectangle"
            | "GenericCode"
            | "GenericInitCode"
            | "Data"
            | "ScopeTrigger"
            | "BitExtender"
    )
}

impl SignalGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds the graph from the top-level elements of `circuit` and the
    /// per-element pin probes returned by the model builder.
    pub fn from_circuit_probes(
        circuit: &CircuitData,
        probes: &ModelProbes,
    ) -> Result<Self, AnalysisError> {
        let mut graph = SignalGraph::new();
        for (i, el) in circuit.elements.iter().enumerate() {
            let Some(row) = probes.element_pins.get(i) else {
                continue;
            };
            let Ok(pins) = element_pins(el) else {
                // Custom subcircuits and unsupported elements are skipped.
                continue;
            };
            let mut inputs: Vec<SignalId> = Vec::new();
            let mut outputs: Vec<SignalId> = Vec::new();
            for (pi, pin) in pins.iter().enumerate() {
                let Some(Some(sig)) = row.get(pi) else {
                    continue;
                };
                match pin.dir {
                    PinDir::Input => inputs.push(*sig),
                    PinDir::Output => outputs.push(*sig),
                    PinDir::Both => {}
                }
            }
            let counted = !is_wiring_element(&el.element_name);
            for &out in &outputs {
                for &inp in &inputs {
                    graph.edges.entry(inp).or_default().push((out, counted));
                }
            }
        }
        Ok(graph)
    }

    pub fn edges(&self) -> &HashMap<SignalId, Vec<(SignalId, bool)>> {
        &self.edges
    }

    fn reachable(&self, start: SignalId) -> HashSet<SignalId> {
        let mut visited = HashSet::new();
        let mut stack = vec![start];
        while let Some(s) = stack.pop() {
            if !visited.insert(s) {
                continue;
            }
            if let Some(next) = self.edges.get(&s) {
                for &(t, _) in next {
                    if !visited.contains(&t) {
                        stack.push(t);
                    }
                }
            }
        }
        visited
    }

    fn has_cycle_from(&self, start: SignalId) -> bool {
        let mut on_stack = HashSet::new();
        let mut done = HashSet::new();
        fn dfs(
            graph: &SignalGraph,
            s: SignalId,
            on_stack: &mut HashSet<SignalId>,
            done: &mut HashSet<SignalId>,
        ) -> bool {
            if on_stack.contains(&s) {
                return true;
            }
            if done.contains(&s) {
                return false;
            }
            on_stack.insert(s);
            if let Some(next) = graph.edges.get(&s) {
                for &(t, _) in next {
                    if dfs(graph, t, on_stack, done) {
                        return true;
                    }
                }
            }
            on_stack.remove(&s);
            done.insert(s);
            false
        }
        dfs(self, start, &mut on_stack, &mut done)
    }

    fn max_path_from(&self, start: SignalId) -> usize {
        let mut best: HashMap<SignalId, usize> = HashMap::new();
        fn dfs(
            graph: &SignalGraph,
            s: SignalId,
            depth: usize,
            best: &mut HashMap<SignalId, usize>,
            max: &mut usize,
        ) {
            if let Some(&d) = best.get(&s)
                && d >= depth
            {
                return;
            }
            best.insert(s, depth);
            if depth > *max {
                *max = depth;
            }
            if let Some(next) = graph.edges.get(&s) {
                for &(t, counted) in next {
                    let nd = depth + usize::from(counted);
                    dfs(graph, t, nd, best, max);
                }
            }
        }
        let mut max = 0;
        dfs(self, start, 0, &mut best, &mut max);
        max
    }
}

/// Determines which inputs an output depends on (`DependencyAnalyser`).
#[derive(Clone, Debug)]
pub struct DependencyAnalyser {
    reachable: HashMap<SignalId, HashSet<SignalId>>,
    input_ids: Vec<SignalId>,
}

impl DependencyAnalyser {
    pub fn new(graph: &SignalGraph, input_ids: &[SignalId]) -> Self {
        let mut reachable = HashMap::new();
        for &id in input_ids {
            reachable.insert(id, graph.reachable(id));
        }
        DependencyAnalyser {
            reachable,
            input_ids: input_ids.to_vec(),
        }
    }

    /// Returns the input signals the given output depends on.
    pub fn get_inputs<T: Clone>(&self, output_id: SignalId, inputs: &[(SignalId, T)]) -> Vec<T> {
        let mut out = Vec::new();
        for (id, sig) in inputs {
            if let Some(set) = self.reachable.get(id)
                && set.contains(&output_id)
            {
                out.push(sig.clone());
            }
        }
        out
    }

    /// Number of model steps needed to analyse all outputs.
    pub fn get_required_steps<T>(&self, outputs: &[(SignalId, T)]) -> u64 {
        let mut num = 0u64;
        for (id, _) in outputs {
            let n = self
                .input_ids
                .iter()
                .filter(|&&inp| {
                    self.reachable
                        .get(&inp)
                        .map(|set| set.contains(id))
                        .unwrap_or(false)
                })
                .count();
            num += 1u64 << n;
        }
        num
    }
}

/// Cycle detector (`CycleDetector`).
pub struct CycleDetector;

impl CycleDetector {
    /// Checks the graph reachable from the given input signals for cycles.
    pub fn check_for_cycles(
        graph: &SignalGraph,
        input_ids: &[SignalId],
    ) -> Result<(), AnalysisError> {
        for &id in input_ids {
            if graph.has_cycle_from(id) {
                return Err(AnalysisError::new(
                    "The circuit contains cycles. It's not possible to analyze such a circuit.",
                ));
            }
        }
        Ok(())
    }
}

/// Maximum path length analyser (`PathLenAnalyser`).
#[derive(Clone, Debug, Default)]
pub struct PathLenAnalyser {
    max_depth: usize,
}

impl PathLenAnalyser {
    pub fn new(graph: &SignalGraph, input_ids: &[SignalId]) -> Self {
        let mut max_depth = 0;
        for &id in input_ids {
            max_depth = max_depth.max(graph.max_path_from(id));
        }
        PathLenAnalyser { max_depth }
    }

    pub fn get_max_path_len(&self) -> usize {
        self.max_depth
    }
}
