//! State numbering optimizer (port of `de.neemann.digital.fsm.Optimizer`).
//!
//! The complexity metric is identical to Java: the FSM truth table is created
//! for the current numbering and every result column is minimised with
//! Quine-McCluskey; the complexity of all minimal solutions is summed.
//!
//! Unlike the Java implementation, the original numbering is restored after
//! the search and `best` always contains at least the original numbering, so
//! applying the result can never degrade the FSM.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};

use crate::error::FsmError;
use crate::model::Fsm;
use crate::permute::Permute;
use crate::qm::{minimize_all, minimize_complexity};
use crate::transition_table::TransitionTableCreator;

const FAC_TABLE: [i64; 21] = [
    1,
    1,
    2,
    6,
    24,
    120,
    720,
    5040,
    40320,
    362880,
    3628800,
    39916800,
    479001600,
    6227020800,
    87178291200,
    1307674368000,
    20922789888000,
    355687428096000,
    6402373705728000,
    121645100408832000,
    2432902008176640000,
];

/// Java `Optimizer.fac`: factorial, saturated at `i64::MAX` for `n > 20`.
/// Java `menu_fsm_oneBitPerState`: assigns each state a power-of-two number
/// (`1, 2, 4, …`) so every state is represented by one bit. Fails when there
/// are 32 or more states (the bit mask would overflow).
pub fn one_bit_per_state(fsm: &mut Fsm) -> Result<(), FsmError> {
    let states = fsm.states_mut();
    if states.len() >= 32 {
        return Err(FsmError::Expression(
            "too many states for one bit per state".to_string(),
        ));
    }
    let mut mask = 1;
    for state in states {
        state.set_number(mask);
        mask *= 2;
    }
    Ok(())
}

pub fn fac(n: usize) -> i64 {
    if n > 20 { i64::MAX } else { FAC_TABLE[n] }
}

fn bin_ln2(b: i64) -> u32 {
    let mut out_bits = 1u32;
    while out_bits < 62 && (1i64 << out_bits) <= b {
        out_bits += 1;
    }
    out_bits
}

/// Java `Optimizer.getTimeComplexity`.
pub fn get_time_complexity(fsm: &Fsm) -> i64 {
    let size = fsm.states.len() as i64;
    let size_incl_dc = 1i64 << bin_ln2(size - 1);
    if size_incl_dc > 20 {
        return i64::MAX;
    }
    fac(size_incl_dc as usize) / fac((size_incl_dc - size) as usize)
}

/// Java `Optimizer.calcComplexity`.
pub fn calc_complexity(fsm: &Fsm) -> Result<i32, FsmError> {
    let tt = TransitionTableCreator::new(fsm, None).create()?;
    let mut complexity = 0i32;
    for i in 0..tt.result_count() {
        complexity += minimize_complexity(&tt.vars, tt.result(i))? as i32;
    }
    Ok(complexity)
}

/// Per-result minimisation details (useful for diagnostics and tests).
pub fn complexity_details(fsm: &Fsm) -> Result<Vec<(String, Vec<String>, usize)>, FsmError> {
    let tt = TransitionTableCreator::new(fsm, None).create()?;
    let mut out = Vec::new();
    for i in 0..tt.result_count() {
        let exprs = minimize_all(&tt.vars, tt.result(i))?;
        let complexity: usize = exprs.iter().map(|e| e.complexity()).sum();
        out.push((
            tt.result_name(i).to_string(),
            exprs.iter().map(|e| e.to_string()).collect(),
            complexity,
        ));
    }
    Ok(out)
}

pub struct Optimizer {
    fsm: Fsm,
    initial_complexity: i32,
    best_complexity: i32,
    best: Option<Vec<usize>>,
}

impl Optimizer {
    pub fn new(fsm: &Fsm) -> Result<Self, FsmError> {
        let initial_complexity = calc_complexity(fsm)?;
        Ok(Optimizer {
            fsm: fsm.clone(),
            initial_complexity,
            best_complexity: initial_complexity,
            best: None,
        })
    }

    pub fn fsm(&self) -> &Fsm {
        &self.fsm
    }

    pub fn fsm_mut(&mut self) -> &mut Fsm {
        &mut self.fsm
    }

    pub fn initial_complexity(&self) -> i32 {
        self.initial_complexity
    }

    pub fn best_complexity(&self) -> i32 {
        self.best_complexity
    }

    pub fn best(&self) -> Option<&[usize]> {
        self.best.as_deref()
    }

    fn original_numbers(&self) -> Vec<usize> {
        self.fsm
            .states
            .iter()
            .map(|s| if s.number < 0 { 0 } else { s.number as usize })
            .collect()
    }

    fn restore_numbers(&mut self, numbers: &[usize]) {
        for (s, n) in self.fsm.states.iter_mut().zip(numbers.iter()) {
            s.number = *n as i32;
        }
    }

    /// Java `Optimizer.optimizeFSM` (single threaded).
    pub fn optimize_fsm(&mut self) -> Result<&mut Self, FsmError> {
        let original = self.original_numbers();
        let start_complexity = calc_complexity(&self.fsm)?;
        let mut best_complexity = start_complexity;
        let mut best = original.clone();

        let size = self.fsm.states.len();
        let size_incl_dc = 1usize << bin_ln2(size as i64 - 1);
        let fsm = &mut self.fsm;
        Permute::permute(size, size_incl_dc, &mut |perm| {
            for i in 0..size {
                fsm.states[i].set_number(perm[i] as i32);
            }
            let c = calc_complexity(fsm)?;
            if c < best_complexity {
                best_complexity = c;
                best = perm[..size].to_vec();
            }
            Ok(())
        })?;

        self.restore_numbers(&original);
        self.best_complexity = best_complexity;
        self.best = Some(best);
        Ok(self)
    }

    /// Java `Optimizer.optimizeFSMParallel`: evaluates permutations on all
    /// available cores and waits for completion.
    pub fn optimize_fsm_parallel(&mut self) -> Result<&mut Self, FsmError> {
        let stop = Arc::new(AtomicBool::new(false));
        self.optimize_fsm_parallel_cancellable(stop)
    }

    /// Parallel optimizer with an external cancellation flag.
    pub fn optimize_fsm_parallel_cancellable(
        &mut self,
        stop: Arc<AtomicBool>,
    ) -> Result<&mut Self, FsmError> {
        let original = self.original_numbers();
        let start_complexity = calc_complexity(&self.fsm)?;
        let mut best_complexity = start_complexity;
        let mut best = original.clone();

        let size = self.fsm.states.len();
        if size == 0 {
            self.best_complexity = best_complexity;
            self.best = Some(best);
            return Ok(self);
        }
        let size_incl_dc = 1usize << bin_ln2(size as i64 - 1);
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .clamp(1, 16);

        let (tx, rx) = sync_channel::<Vec<Vec<usize>>>(4);
        let rx = Arc::new(Mutex::new(rx));
        let stop_flag = Arc::clone(&stop);
        let base_fsm = self.fsm.clone();

        #[allow(clippy::type_complexity)]
        let results: Vec<Result<(i32, Option<Vec<usize>>), FsmError>> =
            std::thread::scope(|scope| {
                let producer = scope.spawn(move || {
                    let mut chunk: Vec<Vec<usize>> = Vec::with_capacity(64);
                    let res = Permute::permute(size, size_incl_dc, &mut |p| {
                        if stop_flag.load(Ordering::Relaxed) {
                            return Err(FsmError::Expression("stopped".into()));
                        }
                        chunk.push(p[..size].to_vec());
                        if chunk.len() >= 64 {
                            let send = std::mem::take(&mut chunk);
                            if tx.send(send).is_err() {
                                return Err(FsmError::Expression("stopped".into()));
                            }
                        }
                        Ok(())
                    });
                    if res.is_ok() && !chunk.is_empty() {
                        let _ = tx.send(chunk);
                    }
                    drop(tx);
                });

                let mut handles = Vec::new();
                for _ in 0..workers {
                    let rx = Arc::clone(&rx);
                    let stop = Arc::clone(&stop);
                    let mut fsm = base_fsm.clone();
                    handles.push(scope.spawn(
                        move || -> Result<(i32, Option<Vec<usize>>), FsmError> {
                            let mut local_best = i32::MAX;
                            let mut local_perm: Option<Vec<usize>> = None;
                            loop {
                                let chunk = {
                                    let guard = rx.lock().unwrap();
                                    guard.recv()
                                };
                                let Ok(chunk) = chunk else {
                                    break;
                                };
                                for p in chunk {
                                    if stop.load(Ordering::Relaxed) {
                                        break;
                                    }
                                    for i in 0..size {
                                        fsm.states[i].set_number(p[i] as i32);
                                    }
                                    let c = calc_complexity(&fsm)?;
                                    if c < local_best {
                                        local_best = c;
                                        local_perm = Some(p);
                                    }
                                }
                            }
                            Ok((local_best, local_perm))
                        },
                    ));
                }

                let _ = producer.join();
                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or_else(|_| Err(FsmError::Expression("worker panicked".into())))
                    })
                    .collect()
            });

        for res in results {
            let (c, perm) = res?;
            if let Some(perm) = perm
                && c < best_complexity
            {
                best_complexity = c;
                best = perm;
            }
        }

        self.restore_numbers(&original);
        self.best_complexity = best_complexity;
        self.best = Some(best);
        Ok(self)
    }

    /// Java `Optimizer.applyBest`.
    pub fn apply_best(&mut self) -> &mut Self {
        if let Some(best) = &self.best {
            for (s, n) in self.fsm.states.iter_mut().zip(best.iter()) {
                s.number = *n as i32;
            }
        }
        self
    }

    /// Runs the sequential optimizer and applies the best numbering.
    pub fn optimize_and_apply(&mut self) -> Result<&mut Self, FsmError> {
        self.optimize_fsm()?.apply_best();
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fac_matches_java() {
        assert_eq!(fac(1), 1);
        assert_eq!(fac(2), 2);
        assert_eq!(fac(3), 6);
        assert_eq!(fac(4), 24);
        assert_eq!(fac(5), 120);
        assert_eq!(fac(6), 720);
        assert_eq!(fac(7), 5040);
        assert_eq!(fac(20), 2432902008176640000);
        assert_eq!(fac(21), i64::MAX);
    }
}
