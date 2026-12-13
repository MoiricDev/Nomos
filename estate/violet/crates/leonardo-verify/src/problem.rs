//! Original problem representation, exact CNF lowering, and lifted original-problem evaluator.

use std::collections::BTreeMap;

use leonardo_core::{LoweringBinding, ViolationKind, ViolationReport};
use serde::{Deserialize, Serialize};

/// Constraint expressed in original problem semantics (1-based signed literals).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OriginalConstraint {
    Clause { lits: Vec<i32> },
    AtLeastOne { lits: Vec<i32> },
    AtMostOne { lits: Vec<i32> },
    ExactlyOne { lits: Vec<i32> },
    ResourceCap { terms: Vec<(i32, i64)>, max_cap: i64 },
}

/// Complete original specification instance prior to CNF lowering or reduction.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OriginalProblem {
    pub num_vars: usize,
    pub constraints: Vec<OriginalConstraint>,
    pub var_names: BTreeMap<u32, String>,
}

/// Lowered CNF paired with total variable count (`1..=total_vars`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoweredCnf {
    pub total_vars: usize,
    pub clauses: Vec<Vec<i32>>,
}

impl OriginalProblem {
    /// Compile all original constraints into an equisatisfiable CNF using exact encodings.
    pub fn lower_to_cnf(&self) -> Result<LoweredCnf, String> {
        let mut next_var = i32::try_from(self.num_vars).map_err(|_| "too many variables")?;
        let mut clauses: Vec<Vec<i32>> = Vec::new();
        for constraint in &self.constraints {
            match constraint {
                OriginalConstraint::Clause { lits }
                | OriginalConstraint::AtLeastOne { lits } => {
                    validate_lits(lits, self.num_vars)?;
                    clauses.push(lits.clone());
                }
                OriginalConstraint::AtMostOne { lits } => {
                    validate_lits(lits, self.num_vars)?;
                    encode_at_most_one(lits, &mut next_var, &mut clauses);
                }
                OriginalConstraint::ExactlyOne { lits } => {
                    validate_lits(lits, self.num_vars)?;
                    clauses.push(lits.clone());
                    encode_at_most_one(lits, &mut next_var, &mut clauses);
                }
                OriginalConstraint::ResourceCap { terms, max_cap } => {
                    encode_resource_cap(terms, *max_cap, self.num_vars, &mut next_var, &mut clauses)?;
                }
            }
        }
        Ok(LoweredCnf {
            total_vars: usize::try_from(next_var).unwrap_or(0),
            clauses,
        })
    }
}

fn validate_lits(lits: &[i32], num_vars: usize) -> Result<(), String> {
    for &lit in lits {
        let v = lit.unsigned_abs() as usize;
        if v == 0 || v > num_vars {
            return Err(format!("literal {lit} out of variable range 1..={num_vars}"));
        }
    }
    Ok(())
}

fn encode_at_most_one(lits: &[i32], next_var: &mut i32, clauses: &mut Vec<Vec<i32>>) {
    if lits.len() <= 4 {
        for i in 0..lits.len() {
            for j in (i + 1)..lits.len() {
                clauses.push(vec![-lits[i], -lits[j]]);
            }
        }
        return;
    }
    // Sequential counter for <= 1.
    let n = lits.len();
    let base = *next_var + 1;
    *next_var += i32::try_from(n - 1).expect("amo var overflow");
    clauses.push(vec![-lits[0], base]);
    for (i, &lit) in lits.iter().enumerate().take(n - 1).skip(1) {
        let prev = base + i32::try_from(i - 1).unwrap();
        let curr = base + i32::try_from(i).unwrap();
        clauses.push(vec![-prev, curr]);
        clauses.push(vec![-lit, curr]);
        clauses.push(vec![-lit, -prev]);
    }
    let last_prev = base + i32::try_from(n - 2).unwrap();
    clauses.push(vec![-lits[n - 1], -last_prev]);
}

fn encode_resource_cap(
    terms: &[(i32, i64)],
    max_cap: i64,
    num_vars: usize,
    next_var: &mut i32,
    clauses: &mut Vec<Vec<i32>>,
) -> Result<(), String> {
    if max_cap < 0 {
        return Err("negative resource cap is not supported in CNF encoder".into());
    }
    for &(lit, weight) in terms {
        validate_lits(&[lit], num_vars)?;
        if weight < 0 {
            return Err("negative term weight is not supported in CNF encoder".into());
        }
    }
    let active: Vec<(i32, usize)> = terms
        .iter()
        .filter(|(_, w)| *w > 0)
        .map(|&(l, w)| (l, usize::try_from(w).unwrap_or(usize::MAX)))
        .collect();
    if active.is_empty() {
        return Ok(());
    }
    let cap = usize::try_from(max_cap).map_err(|_| "cap overflow")?;
    let overflow = cap + 1;
    if overflow > 512 {
        return Err("resource cap exceeds bounded unary DP threshold (511)".into());
    }
    // Monotonic prefix-sum DP: ge[i][s] = 1 if weighted sum of prefix 0..=i >= s (1 <= s <= overflow).
    let mut prev_row: Vec<i32> = Vec::new();
    for (idx, &(lit, weight)) in active.iter().enumerate() {
        let mut curr_row = Vec::with_capacity(overflow + 1);
        curr_row.push(0); // unused s = 0
        for s in 1..=overflow {
            *next_var += 1;
            let var = *next_var;
            curr_row.push(var);
            if idx == 0 {
                if s <= weight {
                    clauses.push(vec![-lit, var]);
                } else {
                    clauses.push(vec![-var]);
                }
            } else {
                clauses.push(vec![-prev_row[s], var]);
                if s <= weight {
                    clauses.push(vec![-lit, var]);
                } else {
                    clauses.push(vec![-lit, -prev_row[s - weight], var]);
                }
            }
        }
        prev_row = curr_row;
    }
    clauses.push(vec![-prev_row[overflow]]);
    Ok(())
}

fn eval_lit(lit: i32, assignment: &[bool]) -> Result<bool, String> {
    let idx = usize::try_from(lit.unsigned_abs()).map_err(|_| "invalid lit")?;
    if idx == 0 || idx > assignment.len() {
        return Err(format!("literal {lit} out of assignment bounds"));
    }
    let raw = assignment[idx - 1];
    Ok(if lit > 0 { raw } else { !raw })
}

/// Evaluate an assignment (`assignment[v - 1]` for 1-based var `v`) directly against original constraints.
pub fn evaluate_original_problem(
    problem: &OriginalProblem,
    assignment: &[bool],
) -> Result<(), String> {
    if assignment.len() != problem.num_vars {
        return Err(format!(
            "expected {} original variables, got {}",
            problem.num_vars,
            assignment.len()
        ));
    }
    for (idx, constraint) in problem.constraints.iter().enumerate() {
        match constraint {
            OriginalConstraint::Clause { lits }
            | OriginalConstraint::AtLeastOne { lits } => {
                let mut sat = false;
                for &lit in lits {
                    sat |= eval_lit(lit, assignment)?;
                }
                if !sat {
                    return Err(format!("constraint {idx} (clause/at-least-one) unsatisfied"));
                }
            }
            OriginalConstraint::AtMostOne { lits } => {
                let mut trues = 0usize;
                for &lit in lits {
                    if eval_lit(lit, assignment)? {
                        trues += 1;
                    }
                }
                if trues > 1 {
                    return Err(format!("constraint {idx} (at-most-one) violated: {trues} true"));
                }
            }
            OriginalConstraint::ExactlyOne { lits } => {
                let mut trues = 0usize;
                for &lit in lits {
                    if eval_lit(lit, assignment)? {
                        trues += 1;
                    }
                }
                if trues != 1 {
                    return Err(format!("constraint {idx} (exactly-one) violated: {trues} true"));
                }
            }
            OriginalConstraint::ResourceCap { terms, max_cap } => {
                let mut total: i64 = 0;
                for &(lit, weight) in terms {
                    if eval_lit(lit, assignment)? {
                        total = total
                            .checked_add(weight)
                            .ok_or_else(|| "resource sum overflow".to_string())?;
                    }
                }
                if total > *max_cap {
                    return Err(format!(
                        "constraint {idx} (resource_cap) violated: {total} > {max_cap}"
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Lift a solver-space literal assignment back via `LoweringBinding::public_var_map` and verify original constraints.
pub fn lifted_evaluate(
    problem: &OriginalProblem,
    binding: &LoweringBinding,
    solver_model: &[i32],
) -> Result<Vec<bool>, ViolationReport> {
    let mut solver_vals: BTreeMap<u32, bool> = BTreeMap::new();
    for &lit in solver_model {
        let var = lit.unsigned_abs();
        let val = lit > 0;
        if let Some(prev) = solver_vals.insert(var, val)
            && prev != val
        {
            return Err(ViolationReport {
                kind: ViolationKind::CounterexampleWitness,
                message: format!("conflicting assignments for solver var {var}"),
                offending_node: None,
                witness_payload: None,
            });
        }
    }
    if binding.public_var_map.len() != problem.num_vars {
        return Err(ViolationReport {
            kind: ViolationKind::NonReflectedObservable,
            message: format!(
                "lowering binding maps {} vars, problem requires {}",
                binding.public_var_map.len(),
                problem.num_vars
            ),
            offending_node: None,
            witness_payload: None,
        });
    }
    let mut assignment = vec![false; problem.num_vars];
    for (orig_idx, mapping) in binding.public_var_map.iter().enumerate() {
        let solver_bit = solver_vals.get(&mapping.var_id).copied().unwrap_or(false);
        assignment[orig_idx] = if mapping.positive_polarity {
            solver_bit
        } else {
            !solver_bit
        };
    }
    if let Err(msg) = evaluate_original_problem(problem, &assignment) {
        let payload = serde_json::to_vec(&assignment).ok();
        return Err(ViolationReport {
            kind: ViolationKind::CounterexampleWitness,
            message: msg,
            offending_node: None,
            witness_payload: payload,
        });
    }
    Ok(assignment)
}
