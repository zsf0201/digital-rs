//! Prime implicant selectors (`analyse/quinemc/primeselector`).

use super::TableRow;
use std::collections::BTreeSet;

/// Java `PrimeSelector`.
pub trait PrimeSelector {
    fn select(
        &mut self,
        primes: &mut Vec<TableRow>,
        primes_avail: &mut Vec<TableRow>,
        term_indices: &mut BTreeSet<usize>,
    );

    fn get_all_solutions(&self) -> Option<Vec<Vec<TableRow>>> {
        None
    }
}

/// Java `PrimeSelectorDefault`.
pub struct PrimeSelectorDefault {
    inner: Option<Box<dyn PrimeSelector>>,
}

impl Default for PrimeSelectorDefault {
    fn default() -> Self {
        PrimeSelectorDefault { inner: None }
    }
}

impl PrimeSelectorDefault {
    pub fn new() -> Self {
        Self::default()
    }
}

impl PrimeSelector for PrimeSelectorDefault {
    fn select(
        &mut self,
        primes: &mut Vec<TableRow>,
        primes_avail: &mut Vec<TableRow>,
        term_indices: &mut BTreeSet<usize>,
    ) {
        let mut ps: Box<dyn PrimeSelector> = if primes_avail.len() <= 22 {
            Box::new(BruteForceGetAll::new())
        } else {
            Box::new(LargestFirst)
        };
        ps.select(primes, primes_avail, term_indices);
        self.inner = Some(ps);
    }

    fn get_all_solutions(&self) -> Option<Vec<Vec<TableRow>>> {
        self.inner.as_ref().and_then(|ps| ps.get_all_solutions())
    }
}

fn masks_by_popcount(n: usize) -> Vec<u32> {
    let comb = 1u32 << n;
    let mut list: Vec<u32> = (1..comb).collect();
    list.sort_by_key(|m| m.count_ones());
    list
}

/// Java `BruteForce`.
pub struct BruteForce;

impl PrimeSelector for BruteForce {
    fn select(
        &mut self,
        primes: &mut Vec<TableRow>,
        primes_avail: &mut Vec<TableRow>,
        term_indices: &mut BTreeSet<usize>,
    ) {
        if primes_avail.len() > 31 {
            panic!("to many primes");
        }
        let list = masks_by_popcount(primes_avail.len());
        for mask in list {
            let mut l: Vec<usize> = term_indices.iter().copied().collect();
            let mut m = mask;
            for p in primes_avail.iter() {
                if (m & 1) != 0 {
                    l.retain(|x| !p.source.contains(x));
                }
                m >>= 1;
            }
            if l.is_empty() {
                let mut m = mask;
                for p in primes_avail.iter() {
                    if (m & 1) != 0 {
                        primes.push(p.clone());
                    }
                    m >>= 1;
                }
                return;
            }
        }
        panic!("BruteForce Error!");
    }
}

/// Java `BruteForceGetAll`.
pub struct BruteForceGetAll {
    found_solutions: Option<Vec<Vec<TableRow>>>,
}

impl Default for BruteForceGetAll {
    fn default() -> Self {
        BruteForceGetAll {
            found_solutions: None,
        }
    }
}

impl BruteForceGetAll {
    pub fn new() -> Self {
        Self::default()
    }
}

impl PrimeSelector for BruteForceGetAll {
    fn select(
        &mut self,
        primes: &mut Vec<TableRow>,
        primes_avail: &mut Vec<TableRow>,
        term_indices: &mut BTreeSet<usize>,
    ) {
        if primes_avail.len() > 31 {
            panic!("to many primes");
        }
        let list = masks_by_popcount(primes_avail.len());
        let mut primes_used = 0u32;
        let mut found: Vec<Vec<TableRow>> = Vec::new();
        for mask in list {
            if primes_used != 0 && mask.count_ones() > primes_used {
                break;
            }
            let mut indices_open: Vec<usize> = term_indices.iter().copied().collect();
            let mut m = mask;
            for p in primes_avail.iter() {
                if (m & 1) != 0 {
                    indices_open.retain(|x| !p.source.contains(x));
                }
                m >>= 1;
            }
            if indices_open.is_empty() {
                primes_used = mask.count_ones();
                let mut single = primes.clone();
                let mut m = mask;
                for p in primes_avail.iter() {
                    if (m & 1) != 0 {
                        single.push(p.clone());
                    }
                    m >>= 1;
                }
                found.push(single);
            }
        }
        primes.clear();
        if let Some(first) = found.first() {
            primes.extend(first.iter().cloned());
        }
        self.found_solutions = Some(found);
    }

    fn get_all_solutions(&self) -> Option<Vec<Vec<TableRow>>> {
        self.found_solutions.clone()
    }
}

/// Java `LargestFirst`.
pub struct LargestFirst;

impl PrimeSelector for LargestFirst {
    fn select(
        &mut self,
        primes: &mut Vec<TableRow>,
        primes_avail: &mut Vec<TableRow>,
        term_indices: &mut BTreeSet<usize>,
    ) {
        while !term_indices.is_empty() {
            let mut best_row: Option<TableRow> = None;
            let mut max_count = 0usize;
            for tr in primes_avail.iter() {
                let count = tr
                    .source
                    .iter()
                    .filter(|i| term_indices.contains(i))
                    .count();
                if count > max_count {
                    max_count = count;
                    best_row = Some(tr.clone());
                }
            }
            let Some(best) = best_row else {
                break;
            };
            primes.push(best.clone());
            if let Some(pos) = primes_avail.iter().position(|r| r == &best) {
                primes_avail.remove(pos);
            }
            term_indices.retain(|i| !best.source.contains(i));
        }
    }
}
