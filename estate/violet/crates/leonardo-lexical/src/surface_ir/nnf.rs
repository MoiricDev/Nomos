//! Negation Normal Form (NNF) conversion and pre-allocation DNF size estimation.
#![forbid(unsafe_code)]

use super::ast::SurfaceExpr;
use crate::cir::{DescriptorAtom, SpecFrameDescriptor};

#[derive(Clone, Debug)]
pub(crate) enum Nnf {
    Const(bool),
    Lit(DescriptorAtom),
    And(Vec<Nnf>),
    Or(Vec<Nnf>),
}

pub(crate) fn to_nnf(
    expr: &SurfaceExpr,
    negated: bool,
    desc: &SpecFrameDescriptor,
) -> Result<Nnf, String> {
    match expr {
        SurfaceExpr::Const { value } => Ok(Nnf::Const(if negated { !*value } else { *value })),
        SurfaceExpr::Atom { atom } => {
            let norm = atom.normalize_to_descriptor(desc)?;
            Ok(Nnf::Lit(if negated { norm.negate(desc)? } else { norm }))
        }
        SurfaceExpr::Not { expr } => to_nnf(expr, !negated, desc),
        SurfaceExpr::And { items } => {
            let sub = items.iter().map(|e| to_nnf(e, negated, desc)).collect::<Result<Vec<_>, _>>()?;
            if negated { simplify_or(sub) } else { simplify_and(sub) }
        }
        SurfaceExpr::Or { items } => {
            let sub = items.iter().map(|e| to_nnf(e, negated, desc)).collect::<Result<Vec<_>, _>>()?;
            if negated { simplify_and(sub) } else { simplify_or(sub) }
        }
        SurfaceExpr::Implies { antecedent, consequent } => {
            if negated {
                simplify_and(vec![to_nnf(antecedent, false, desc)?, to_nnf(consequent, true, desc)?])
            } else {
                simplify_or(vec![to_nnf(antecedent, true, desc)?, to_nnf(consequent, false, desc)?])
            }
        }
        SurfaceExpr::Xor { lhs, rhs } => {
            let (a_pos, a_neg) = (to_nnf(lhs, false, desc)?, to_nnf(lhs, true, desc)?);
            let (b_pos, b_neg) = (to_nnf(rhs, false, desc)?, to_nnf(rhs, true, desc)?);
            if negated {
                simplify_or(vec![simplify_and(vec![a_pos, b_pos])?, simplify_and(vec![a_neg, b_neg])?])
            } else {
                simplify_or(vec![simplify_and(vec![a_pos, b_neg])?, simplify_and(vec![a_neg, b_pos])?])
            }
        }
        SurfaceExpr::Unless { main, exception, biconditional } => {
            if *biconditional {
                to_nnf(&SurfaceExpr::Xor { lhs: main.clone(), rhs: exception.clone() }, negated, desc)
            } else {
                to_nnf(
                    &SurfaceExpr::Or { items: vec![(**main).clone(), (**exception).clone()] },
                    negated,
                    desc,
                )
            }
        }
    }
}

fn simplify_and(items: Vec<Nnf>) -> Result<Nnf, String> {
    let mut flat = Vec::new();
    for item in items {
        match item {
            Nnf::Const(false) => return Ok(Nnf::Const(false)),
            Nnf::Const(true) => {}
            Nnf::And(sub) => flat.extend(sub),
            other => flat.push(other),
        }
    }
    Ok(match flat.len() {
        0 => Nnf::Const(true),
        1 => flat.remove(0),
        _ => Nnf::And(flat),
    })
}

fn simplify_or(items: Vec<Nnf>) -> Result<Nnf, String> {
    let mut flat = Vec::new();
    for item in items {
        match item {
            Nnf::Const(true) => return Ok(Nnf::Const(true)),
            Nnf::Const(false) => {}
            Nnf::Or(sub) => flat.extend(sub),
            other => flat.push(other),
        }
    }
    Ok(match flat.len() {
        0 => Nnf::Const(false),
        1 => flat.remove(0),
        _ => Nnf::Or(flat),
    })
}

pub(crate) fn estimate_dnf_clauses(nnf: &Nnf) -> usize {
    match nnf {
        Nnf::Const(false) => 0,
        Nnf::Const(true) | Nnf::Lit(_) => 1,
        Nnf::Or(items) => items.iter().fold(0usize, |acc, it| acc.saturating_add(estimate_dnf_clauses(it))),
        Nnf::And(items) => items.iter().fold(1usize, |acc, it| acc.saturating_mul(estimate_dnf_clauses(it))),
    }
}
