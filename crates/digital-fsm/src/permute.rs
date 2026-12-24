//! Permutation generator (port of `de.neemann.digital.fsm.Permute`).
//!
//! `permute(size, range)` emits all ordered selections of `size` numbers out
//! of `0..range` in the same order as the Java implementation (the emitted
//! slice has length `range`; only the first `size` entries are meaningful for
//! state numbering).

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use crate::error::FsmError;

pub struct Permute;

impl Permute {
    /// Java `Permute.permute(size, range, listener)`.
    pub fn permute(
        size: usize,
        range: usize,
        listener: &mut dyn FnMut(&[usize]) -> Result<(), FsmError>,
    ) -> Result<(), FsmError> {
        if size > range {
            return Ok(());
        }
        let mut perms: Vec<usize> = (0..range).collect();
        permute_rec(&mut perms, 0, size, listener)
    }

    /// Java `Permute.permute(size, listener)`.
    pub fn permute_size(
        size: usize,
        listener: &mut dyn FnMut(&[usize]) -> Result<(), FsmError>,
    ) -> Result<(), FsmError> {
        Self::permute(size, size, listener)
    }

    /// Collects all permutations (useful for tests and small state counts).
    pub fn permute_all(size: usize, range: usize) -> Vec<Vec<usize>> {
        let mut out = Vec::new();
        let _ = Self::permute(size, range, &mut |p| {
            out.push(p.to_vec());
            Ok(())
        });
        out
    }
}

fn permute_rec(
    perms: &mut [usize],
    fixed: usize,
    size: usize,
    listener: &mut dyn FnMut(&[usize]) -> Result<(), FsmError>,
) -> Result<(), FsmError> {
    if fixed == size {
        return listener(perms);
    }
    permute_rec(perms, fixed + 1, size, listener)?;
    for i in (fixed + 1)..perms.len() {
        perms.swap(fixed, i);
        permute_rec(perms, fixed + 1, size, listener)?;
        perms.swap(fixed, i);
    }
    Ok(())
}

/// Java `Permute.Divider`: forwards every `div`-th permutation.
pub struct Divider<'a> {
    parent: &'a mut dyn FnMut(&[usize]) -> Result<(), FsmError>,
    div: usize,
    count: usize,
}

impl<'a> Divider<'a> {
    pub fn new(parent: &'a mut dyn FnMut(&[usize]) -> Result<(), FsmError>, div: usize) -> Self {
        Divider {
            parent,
            div,
            count: 0,
        }
    }

    pub fn perm(&mut self, perm: &[usize]) -> Result<(), FsmError> {
        self.count += 1;
        if self.count >= self.div {
            self.count = 0;
            (self.parent)(perm)
        } else {
            Ok(())
        }
    }
}

struct PermState {
    queue: VecDeque<Vec<usize>>,
    running: bool,
}

/// Java `Permute.PermPull`: a background producer feeding a bounded queue.
pub struct PermPull {
    state: Arc<(Mutex<PermState>, Condvar)>,
    handle: Option<JoinHandle<()>>,
}

const MAXSIZE: usize = 50;

impl PermPull {
    pub fn new(size: usize, range: usize) -> Self {
        let state = Arc::new((
            Mutex::new(PermState {
                queue: VecDeque::new(),
                running: true,
            }),
            Condvar::new(),
        ));
        let st = Arc::clone(&state);
        let handle = std::thread::spawn(move || {
            let (lock, cvar) = &*st;
            let _ = Permute::permute(size, range, &mut |p| {
                let mut guard = lock.lock().unwrap();
                while guard.queue.len() >= MAXSIZE && guard.running {
                    guard = cvar.wait(guard).unwrap();
                }
                if !guard.running {
                    return Err(FsmError::Expression("terminated".into()));
                }
                guard.queue.push_back(p.to_vec());
                cvar.notify_all();
                Ok(())
            });
            let mut guard = lock.lock().unwrap();
            guard.running = false;
            cvar.notify_all();
        });
        PermPull {
            state,
            handle: Some(handle),
        }
    }

    /// Stops producing new permutations.
    pub fn stop(&self) {
        let (lock, cvar) = &*self.state;
        let mut guard = lock.lock().unwrap();
        guard.running = false;
        cvar.notify_all();
    }

    /// Returns the next permutation, or `None` when exhausted/stopped.
    pub fn next(&self) -> Option<Vec<usize>> {
        let (lock, cvar) = &*self.state;
        let mut guard = lock.lock().unwrap();
        while guard.queue.is_empty() && guard.running {
            guard = cvar.wait(guard).unwrap();
        }
        let item = guard.queue.pop_front();
        cvar.notify_all();
        item
    }

    /// Waits until the producer has finished (or was stopped).
    pub fn wait_for(&self) {
        let (lock, cvar) = &*self.state;
        let mut guard = lock.lock().unwrap();
        while guard.running {
            guard = cvar.wait(guard).unwrap();
        }
    }
}

impl Drop for PermPull {
    fn drop(&mut self) {
        self.stop();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn fac(n: u64) -> u64 {
        (1..=n).product()
    }

    #[test]
    fn permute_simple_counts_and_uniqueness() {
        for i in 3usize..=7 {
            let mut set: BTreeSet<Vec<usize>> = BTreeSet::new();
            Permute::permute_size(i, &mut |p| {
                assert!(set.insert(p.to_vec()));
                Ok(())
            })
            .unwrap();
            assert_eq!(set.len() as u64, fac(i as u64), "i={i}");
        }
    }

    #[test]
    fn permute_range_counts() {
        for r in 1usize..=3 {
            for i in 3usize..=6 {
                let mut set: BTreeSet<Vec<usize>> = BTreeSet::new();
                Permute::permute(i, i + r, &mut |p| {
                    assert!(set.insert(p.to_vec()));
                    Ok(())
                })
                .unwrap();
                assert_eq!(
                    set.len() as u64,
                    fac((i + r) as u64) / fac(r as u64),
                    "i={i}, r={r}"
                );
            }
        }
    }

    #[test]
    fn permute_order_matches_java() {
        let all = Permute::permute_all(4, 4);
        assert_eq!(all.len(), 24);
        assert_eq!(all[0], vec![0, 1, 2, 3]);
        assert_eq!(all[1], vec![0, 1, 3, 2]);
        assert_eq!(all[2], vec![0, 2, 1, 3]);
        assert_eq!(all[23], vec![3, 0, 1, 2]);
    }

    #[test]
    fn perm_pull_streams_and_stops() {
        let pp = PermPull::new(4, 4);
        let first = pp.next().unwrap();
        assert_eq!(first, vec![0, 1, 2, 3]);
        pp.stop();
        let mut count = 1;
        while pp.next().is_some() {
            count += 1;
        }
        assert!(count <= 24);
        pp.wait_for();
    }
}
