//! Deterministic pure-Rust `SurfaceIR -> CoreCIR` lowerer preserving explicit guard scope
//! and enforcing pre-allocation AST and DNF expansion limits.
#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

use super::ast::{Operand, SurfaceAtom, SurfaceExpr, SurfaceLimits};
use super::nnf::{Nnf, estimate_dnf_clauses, to_nnf};
use super::proposal::SurfaceIrProposal;
use crate::cir::{
    CirProposal, CmpOp, DescriptorAtom, DescriptorProposal, ProposalStatus, SpecFrameDescriptor,
};

/// Successfully lowered CoreCIR payload bound to a `SpecFrameDescriptor`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LoweredCoreCir {
    pub descriptor_proposal: DescriptorProposal,
    pub legacy_cir: Option<CirProposal>,
    pub estimated_dnf_clauses: usize,
}

/// Explicit lowering result: never panics or silently truncates on overflow.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum LowerOutcome {
    Lowered(LoweredCoreCir),
    OutOfContractDnfOverflow { estimated_clauses: usize, max_clauses: usize },
    OutOfContractClauseWidth { clause_atoms: usize, max_atoms_per_clause: usize },
    OutOfContractGuardOverflow { reason: String },
    OutOfContractAstLimits { reason: String },
    OutOfContractSortError { reason: String },
    ValidationError(String),
}

/// Lower a `SurfaceIrProposal` into CoreCIR under default contract bounds (`<= 8` guard/clauses/atoms).
pub fn lower_to_core_cir(prop: &SurfaceIrProposal, desc: &SpecFrameDescriptor) -> LowerOutcome {
    lower_to_core_cir_with_limits(prop, desc, &SurfaceLimits::default())
}

/// Lower a `SurfaceIrProposal` into CoreCIR under explicit pre-allocation limits.
pub fn lower_to_core_cir_with_limits(
    prop: &SurfaceIrProposal,
    desc: &SpecFrameDescriptor,
    limits: &SurfaceLimits,
) -> LowerOutcome {
    if let Err(e) = desc.validate() {
        return LowerOutcome::ValidationError(e);
    }
    if let Err(e) = prop.verify_frame_digest(desc) {
        return LowerOutcome::ValidationError(e);
    }
    if let Err(reason) = prop.validate_bounds(limits) {
        return LowerOutcome::OutOfContractAstLimits { reason };
    }
    if let Some(g_expr) = &prop.guard
        && let Err(outcome) = validate_expr_sorts(g_expr, desc)
    {
        return outcome;
    }
    if let Err(outcome) = validate_expr_sorts(&prop.rule, desc) {
        return outcome;
    }
    if prop.status != ProposalStatus::Ground {
        let dp = DescriptorProposal {
            status: prop.status,
            frame_digest: desc.digest_hex(),
            precondition: Vec::new(),
            rule_dnf: Vec::new(),
        };
        let legacy_cir = desc.is_legacy_access_compatible().then(|| dp.to_legacy().ok()).flatten();
        return LowerOutcome::Lowered(LoweredCoreCir {
            descriptor_proposal: dp,
            legacy_cir,
            estimated_dnf_clauses: 0,
        });
    }

    let precondition = match &prop.guard {
        None => Vec::new(),
        Some(g_expr) => match to_nnf(g_expr, false, desc) {
            Err(e) => return LowerOutcome::ValidationError(e),
            Ok(nnf_guard) => match extract_conjunctive_guard(&nnf_guard, limits.max_guard_atoms) {
                Ok(atoms) => atoms,
                Err(reason) => return LowerOutcome::OutOfContractGuardOverflow { reason },
            },
        },
    };

    let nnf_rule = match to_nnf(&prop.rule, false, desc) {
        Ok(n) => n,
        Err(e) => return LowerOutcome::ValidationError(e),
    };
    let estimated_clauses = estimate_dnf_clauses(&nnf_rule);
    if estimated_clauses > limits.max_dnf_clauses {
        return LowerOutcome::OutOfContractDnfOverflow {
            estimated_clauses,
            max_clauses: limits.max_dnf_clauses,
        };
    }

    let rule_dnf = match expand_nnf_to_dnf(&nnf_rule, desc, limits) {
        Ok(dnf) => dnf,
        Err(DnfBoundErr::Overflow { estimated_clauses, max_clauses }) => {
            return LowerOutcome::OutOfContractDnfOverflow { estimated_clauses, max_clauses };
        }
        Err(DnfBoundErr::ClauseWidth { clause_atoms, max_atoms_per_clause }) => {
            return LowerOutcome::OutOfContractClauseWidth { clause_atoms, max_atoms_per_clause };
        }
    };

    let descriptor_proposal = DescriptorProposal {
        status: ProposalStatus::Ground,
        frame_digest: desc.digest_hex(),
        precondition,
        rule_dnf,
    };
    let legacy_cir = if desc.is_legacy_access_compatible() {
        match descriptor_proposal.to_legacy() {
            Ok(c) => Some(c),
            Err(e) => return LowerOutcome::ValidationError(e),
        }
    } else {
        None
    };

    LowerOutcome::Lowered(LoweredCoreCir {
        descriptor_proposal,
        legacy_cir,
        estimated_dnf_clauses: estimated_clauses,
    })
}

fn extract_conjunctive_guard(nnf: &Nnf, max_atoms: usize) -> Result<Vec<DescriptorAtom>, String> {
    let mut out = Vec::new();
    collect_guard_atoms(nnf, max_atoms, &mut out)?;
    Ok(out)
}

fn collect_guard_atoms(
    nnf: &Nnf,
    max_atoms: usize,
    out: &mut Vec<DescriptorAtom>,
) -> Result<(), String> {
    match nnf {
        Nnf::Const(true) => Ok(()),
        Nnf::Const(false) => Err("guard simplifies to unsatisfiable constant false".into()),
        Nnf::Lit(a) => {
            if !out.contains(a) {
                if out.len() >= max_atoms {
                    return Err(format!("guard exceeds max {max_atoms} atoms"));
                }
                out.push(a.clone());
            }
            Ok(())
        }
        Nnf::And(items) => {
            for it in items {
                collect_guard_atoms(it, max_atoms, out)?;
            }
            Ok(())
        }
        Nnf::Or(_) => Err("disjunctive guard cannot be represented in conjunctive CoreCIR precondition".into()),
    }
}

enum DnfBoundErr {
    Overflow { estimated_clauses: usize, max_clauses: usize },
    ClauseWidth { clause_atoms: usize, max_atoms_per_clause: usize },
}

fn expand_nnf_to_dnf(
    nnf: &Nnf,
    desc: &SpecFrameDescriptor,
    limits: &SurfaceLimits,
) -> Result<Vec<Vec<DescriptorAtom>>, DnfBoundErr> {
    match nnf {
        Nnf::Const(false) => Ok(Vec::new()),
        Nnf::Const(true) => Ok(vec![Vec::new()]),
        Nnf::Lit(a) => Ok(vec![vec![a.clone()]]),
        Nnf::Or(items) => {
            let mut clauses: Vec<Vec<DescriptorAtom>> = Vec::new();
            for it in items {
                for c in expand_nnf_to_dnf(it, desc, limits)? {
                    if !clauses.contains(&c) {
                        if clauses.len() >= limits.max_dnf_clauses {
                            return Err(DnfBoundErr::Overflow {
                                estimated_clauses: clauses.len() + 1,
                                max_clauses: limits.max_dnf_clauses,
                            });
                        }
                        clauses.push(c);
                    }
                }
            }
            Ok(clauses)
        }
        Nnf::And(items) => {
            let mut acc: Vec<Vec<DescriptorAtom>> = vec![Vec::new()];
            for it in items {
                let rhs = expand_nnf_to_dnf(it, desc, limits)?;
                if rhs.is_empty() {
                    return Ok(Vec::new());
                }
                let mut next: Vec<Vec<DescriptorAtom>> = Vec::new();
                for left_c in &acc {
                    for right_c in &rhs {
                        let Some(merged) = merge_clause(left_c, right_c, desc, limits)? else {
                            continue;
                        };
                        if !next.contains(&merged) {
                            if next.len() >= limits.max_dnf_clauses {
                                return Err(DnfBoundErr::Overflow {
                                    estimated_clauses: next.len() + 1,
                                    max_clauses: limits.max_dnf_clauses,
                                });
                            }
                            next.push(merged);
                        }
                    }
                }
                acc = next;
                if acc.is_empty() {
                    return Ok(Vec::new());
                }
            }
            Ok(acc)
        }
    }
}

fn merge_clause(
    lhs: &[DescriptorAtom],
    rhs: &[DescriptorAtom],
    desc: &SpecFrameDescriptor,
    limits: &SurfaceLimits,
) -> Result<Option<Vec<DescriptorAtom>>, DnfBoundErr> {
    let mut merged = lhs.to_vec();
    for a in rhs {
        if merged.contains(a) {
            continue;
        }
        if let Ok(neg) = a.negate(desc)
            && merged.contains(&neg)
        {
            return Ok(None);
        }
        if merged.len() >= limits.max_atoms_per_clause {
            return Err(DnfBoundErr::ClauseWidth {
                clause_atoms: merged.len() + 1,
                max_atoms_per_clause: limits.max_atoms_per_clause,
            });
        }
        merged.push(a.clone());
    }
    Ok(Some(merged))
}

#[allow(clippy::result_large_err)]
fn validate_expr_sorts(expr: &SurfaceExpr, desc: &SpecFrameDescriptor) -> Result<(), LowerOutcome> {
    match expr {
        SurfaceExpr::Const { .. } => Ok(()),
        SurfaceExpr::Atom { atom } => validate_atom_sort(atom, desc),
        SurfaceExpr::Not { expr } => validate_expr_sorts(expr, desc),
        SurfaceExpr::And { items } | SurfaceExpr::Or { items } => {
            for item in items {
                validate_expr_sorts(item, desc)?;
            }
            Ok(())
        }
        SurfaceExpr::Xor { lhs, rhs }
        | SurfaceExpr::Implies { antecedent: lhs, consequent: rhs }
        | SurfaceExpr::Unless { main: lhs, exception: rhs, .. } => {
            validate_expr_sorts(lhs, desc)?;
            validate_expr_sorts(rhs, desc)
        }
    }
}

#[allow(clippy::result_large_err)]
fn validate_atom_sort(atom: &SurfaceAtom, desc: &SpecFrameDescriptor) -> Result<(), LowerOutcome> {
    enum ConstSort {
        Int(i64),
        Bool,
    }
    let (var_name, const_val) = match (&atom.lhs, &atom.rhs) {
        (Operand::Var { name }, Operand::Int { value })
        | (Operand::Int { value }, Operand::Var { name }) => (name.as_str(), ConstSort::Int(*value)),
        (Operand::Var { name }, Operand::Bool { .. })
        | (Operand::Bool { .. }, Operand::Var { name }) => (name.as_str(), ConstSort::Bool),
        _ => {
            return Err(LowerOutcome::OutOfContractSortError {
                reason: "SurfaceAtom must compare one variable against one typed constant".into(),
            });
        }
    };
    let Some(spec) = desc.var(var_name) else {
        return Err(LowerOutcome::ValidationError(format!(
            "unknown variable '{var_name}' in frame '{}'",
            desc.frame_id
        )));
    };
    if spec.is_bool() {
        if !matches!(atom.op, CmpOp::Eq | CmpOp::Ne) {
            return Err(LowerOutcome::OutOfContractSortError {
                reason: format!(
                    "boolean observable '{var_name}' rejects ordering comparator '{}'",
                    atom.op.as_str()
                ),
            });
        }
        if let ConstSort::Int(n) = const_val
            && n != 0
            && n != 1
        {
            return Err(LowerOutcome::OutOfContractSortError {
                reason: format!(
                    "boolean observable '{var_name}' rejects non-binary constant {n}"
                ),
            });
        }
    } else if matches!(const_val, ConstSort::Bool) {
        return Err(LowerOutcome::OutOfContractSortError {
            reason: format!("integer observable '{var_name}' rejects boolean constant"),
        });
    }
    Ok(())
}
