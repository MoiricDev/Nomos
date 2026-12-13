//! Deterministic pre-reducer with unit propagation, pure-literal/tautology pruning, and assignment lifting.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReducedStatus {
    UnsatDetected,
    SolvedByReduction,
    Residual,
}

/// Output of deterministic CNF pre-reduction preserving lifting map to original variables.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReducedProblem {
    pub total_vars: usize,
    pub status: ReducedStatus,
    pub forced: BTreeMap<u32, bool>,
    pub residual_clauses: Vec<Vec<i32>>,
    pub undecided_vars: Vec<u32>,
}

impl ReducedProblem {
    /// Lift a residual solver assignment back into the full variable assignment (`1..=total_vars`).
    pub fn lift_assignment(&self, residual_lits: &[i32]) -> Result<Vec<i32>, String> {
        let mut merged = self.forced.clone();
        for &lit in residual_lits {
            let var = lit.unsigned_abs();
            if self.undecided_vars.binary_search(&var).is_err() {
                continue;
            }
            let val = lit > 0;
            if let Some(&prev) = merged.get(&var)
                && prev != val
            {
                return Err(format!("residual model conflicts with forced var {var}"));
            }
            merged.insert(var, val);
        }
        let mut out = Vec::with_capacity(self.total_vars);
        for v in 1..=self.total_vars {
            let vu = u32::try_from(v).unwrap();
            let val = merged.get(&vu).copied().unwrap_or(false);
            let sv = i32::try_from(v).unwrap();
            out.push(if val { sv } else { -sv });
        }
        Ok(out)
    }
}

/// Deterministically simplify a CNF via tautology elimination, iterative unit propagation,
/// and bounded pure-literal / subsumption sweeps.
pub fn reduce_cnf(total_vars: usize, raw_clauses: &[Vec<i32>]) -> ReducedProblem {
    let mut forced: BTreeMap<u32, bool> = BTreeMap::new();
    let mut clauses = canonicalize_clauses(raw_clauses);
    if clauses.iter().any(Vec::is_empty) {
        return ReducedProblem {
            total_vars,
            status: ReducedStatus::UnsatDetected,
            forced,
            residual_clauses: vec![vec![]],
            undecided_vars: Vec::new(),
        };
    }

    loop {
        let mut changed = false;
        let mut unit_queue: Vec<i32> = clauses
            .iter()
            .filter_map(|c| (c.len() == 1).then_some(c[0]))
            .collect();
        unit_queue.sort_unstable();
        unit_queue.dedup();
        if !unit_queue.is_empty() {
            for lit in unit_queue {
                let var = lit.unsigned_abs();
                let val = lit > 0;
                if let Some(&prev) = forced.get(&var) {
                    if prev != val {
                        return ReducedProblem {
                            total_vars,
                            status: ReducedStatus::UnsatDetected,
                            forced,
                            residual_clauses: vec![vec![]],
                            undecided_vars: Vec::new(),
                        };
                    }
                } else {
                    forced.insert(var, val);
                    changed = true;
                }
            }
            let next = simplify_under_forced(&clauses, &forced);
            match next {
                None => {
                    return ReducedProblem {
                        total_vars,
                        status: ReducedStatus::UnsatDetected,
                        forced,
                        residual_clauses: vec![vec![]],
                        undecided_vars: Vec::new(),
                    };
                }
                Some(simplified) => clauses = simplified,
            }
        }
        if !changed {
            break;
        }
    }

    // Pure-literal elimination pass (only on clauses remaining after unit propagation).
    let mut pos_seen = BTreeSet::new();
    let mut neg_seen = BTreeSet::new();
    for c in &clauses {
        for &lit in c {
            if lit > 0 {
                pos_seen.insert(lit.unsigned_abs());
            } else {
                neg_seen.insert(lit.unsigned_abs());
            }
        }
    }
    let mut pure_added = false;
    for v in pos_seen.symmetric_difference(&neg_seen) {
        if !forced.contains_key(v) {
            forced.insert(*v, pos_seen.contains(v));
            pure_added = true;
        }
    }
    if pure_added && let Some(simplified) = simplify_under_forced(&clauses, &forced) {
        clauses = simplified;
    }

    let mut active_vars = BTreeSet::new();
    for c in &clauses {
        for &lit in c {
            active_vars.insert(lit.unsigned_abs());
        }
    }
    let undecided_vars: Vec<u32> = active_vars.into_iter().collect();
    let status = if clauses.is_empty() {
        ReducedStatus::SolvedByReduction
    } else {
        ReducedStatus::Residual
    };
    ReducedProblem {
        total_vars,
        status,
        forced,
        residual_clauses: clauses,
        undecided_vars,
    }
}

fn canonicalize_clauses(raw: &[Vec<i32>]) -> Vec<Vec<i32>> {
    let mut out = Vec::new();
    for c in raw {
        let mut sorted = c.clone();
        sorted.sort_unstable();
        sorted.dedup();
        let mut taut = false;
        for w in sorted.windows(2) {
            if w[0] == -w[1] {
                taut = true;
                break;
            }
        }
        if !taut {
            out.push(sorted);
        }
    }
    out.sort();
    out.dedup();
    out
}

fn simplify_under_forced(
    clauses: &[Vec<i32>],
    forced: &BTreeMap<u32, bool>,
) -> Option<Vec<Vec<i32>>> {
    let mut out = Vec::new();
    for c in clauses {
        let mut satisfied = false;
        let mut kept = Vec::with_capacity(c.len());
        for &lit in c {
            let var = lit.unsigned_abs();
            if let Some(&val) = forced.get(&var) {
                let lit_true = if lit > 0 { val } else { !val };
                if lit_true {
                    satisfied = true;
                    break;
                }
            } else {
                kept.push(lit);
            }
        }
        if !satisfied {
            if kept.is_empty() {
                return None;
            }
            out.push(kept);
        }
    }
    out.sort();
    out.dedup();
    Some(out)
}
