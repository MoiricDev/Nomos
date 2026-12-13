//! Fast deterministic 1-step Boolean Constraint Propagation (BCP) lookahead probe.
#![forbid(unsafe_code)]

use std::collections::VecDeque;

use leonardo_verify::reducer::ReducedProblem;

/// Indexed CNF occurrence structure built once per reduced root for O(touched) BCP probing.
#[derive(Clone, Debug)]
pub struct CnfIndex {
    pub num_vars: usize,
    pub num_clauses: usize,
    pub pre_binary_clauses: usize,
    pub clauses: Vec<Vec<i32>>,
    pub clause_lens: Vec<u16>,
    pub clause_horn: Vec<bool>,
    pub pos_occ: Vec<Vec<usize>>,
    pub neg_occ: Vec<Vec<usize>>,
}

/// Output of a deterministic 1-step BCP probe under `L_k = true`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BcpProbe {
    pub conflict_detected: bool,
    pub unit_props_count: usize,
    pub satisfied_clauses_ratio: f64,
    pub residual_binary_delta: f64,
}

impl CnfIndex {
    /// Build literal occurrence lists and per-clause metadata from `reduced`.
    pub fn build(reduced: &ReducedProblem) -> Self {
        let num_vars = reduced.total_vars;
        let clauses = reduced.residual_clauses.clone();
        let num_clauses = clauses.len();
        let mut pos_occ = vec![Vec::new(); num_vars + 1];
        let mut neg_occ = vec![Vec::new(); num_vars + 1];
        let mut clause_lens = Vec::with_capacity(num_clauses);
        let mut clause_horn = Vec::with_capacity(num_clauses);
        let mut pre_binary_clauses = 0usize;

        for (ci, clause) in clauses.iter().enumerate() {
            let len = clause.len();
            if len == 2 {
                pre_binary_clauses += 1;
            }
            clause_lens.push(u16::try_from(len.min(u16::MAX as usize)).unwrap_or(u16::MAX));
            let mut pos_lits = 0usize;
            for &lit in clause {
                let v = lit.unsigned_abs() as usize;
                if v <= num_vars {
                    if lit > 0 {
                        pos_occ[v].push(ci);
                        pos_lits += 1;
                    } else {
                        neg_occ[v].push(ci);
                    }
                }
            }
            clause_horn.push(pos_lits <= 1);
        }

        Self {
            num_vars,
            num_clauses,
            pre_binary_clauses,
            clauses,
            clause_lens,
            clause_horn,
            pos_occ,
            neg_occ,
        }
    }

    /// Run complete unit propagation starting from `choice_var = true` without mutating `self`.
    pub fn probe_choice(&self, reduced: &ReducedProblem, choice_var: u32) -> BcpProbe {
        if let Some(&forced_val) = reduced.forced.get(&choice_var) {
            if !forced_val {
                return BcpProbe {
                    conflict_detected: true,
                    unit_props_count: 0,
                    satisfied_clauses_ratio: 0.0,
                    residual_binary_delta: 0.0,
                };
            }
            return BcpProbe {
                conflict_detected: false,
                unit_props_count: 0,
                satisfied_clauses_ratio: if self.num_clauses == 0 { 1.0 } else { 0.0 },
                residual_binary_delta: 0.0,
            };
        }

        let v_root = choice_var as usize;
        if v_root == 0 || v_root > self.num_vars {
            return BcpProbe {
                conflict_detected: false,
                unit_props_count: 0,
                satisfied_clauses_ratio: 0.0,
                residual_binary_delta: 0.0,
            };
        }

        let mut assign = vec![0i8; self.num_vars + 1];
        let mut clause_sat = vec![false; self.num_clauses];
        let mut clause_rem = self.clause_lens.clone();
        let mut queue = VecDeque::new();

        assign[v_root] = 1;
        queue.push_back(i32::try_from(choice_var).expect("choice var fits i32"));

        let mut conflict_detected = false;
        let mut unit_props_count = 0usize;
        let mut sat_clauses = 0usize;

        while let Some(lit) = queue.pop_front() {
            let v = lit.unsigned_abs() as usize;
            let (sat_list, fals_list) = if lit > 0 {
                (&self.pos_occ[v], &self.neg_occ[v])
            } else {
                (&self.neg_occ[v], &self.pos_occ[v])
            };

            for &ci in sat_list {
                if !clause_sat[ci] {
                    clause_sat[ci] = true;
                    sat_clauses += 1;
                }
            }

            for &ci in fals_list {
                if clause_sat[ci] {
                    continue;
                }
                if clause_rem[ci] <= 1 {
                    clause_rem[ci] = 0;
                    conflict_detected = true;
                    break;
                }
                clause_rem[ci] -= 1;
                if clause_rem[ci] == 1 {
                    let mut found_unit = None;
                    let mut already_sat = false;
                    for &clit in &self.clauses[ci] {
                        let cv = clit.unsigned_abs() as usize;
                        let val = assign[cv];
                        if val == 0 {
                            found_unit = Some(clit);
                        } else if (clit > 0 && val == 1) || (clit < 0 && val == -1) {
                            already_sat = true;
                            break;
                        }
                    }
                    if already_sat {
                        clause_sat[ci] = true;
                        sat_clauses += 1;
                    } else if let Some(u) = found_unit {
                        let uv = u.unsigned_abs() as usize;
                        let need = if u > 0 { 1i8 } else { -1i8 };
                        if assign[uv] == 0 {
                            assign[uv] = need;
                            unit_props_count += 1;
                            queue.push_back(u);
                        } else if assign[uv] != need {
                            conflict_detected = true;
                            break;
                        }
                    } else {
                        conflict_detected = true;
                        break;
                    }
                }
            }
            if conflict_detected {
                break;
            }
        }

        let denom = self.num_clauses.max(1) as f64;
        let mut post_binary = 0usize;
        for ci in 0..self.num_clauses {
            if !clause_sat[ci] && clause_rem[ci] == 2 {
                post_binary += 1;
            }
        }
        let residual_binary_delta =
            (post_binary as f64 - self.pre_binary_clauses as f64) / denom;
        let satisfied_clauses_ratio = if self.num_clauses == 0 {
            1.0
        } else {
            (sat_clauses as f64) / denom
        };

        BcpProbe {
            conflict_detected,
            unit_props_count,
            satisfied_clauses_ratio,
            residual_binary_delta,
        }
    }
}
