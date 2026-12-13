//! Independent pure-Rust direct `SurfaceIR` evaluator (zero DNF lowering)
//! and direct SMT-LIB2 encoder.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use leonardo_verify::z3_adapter::SmtVal;

pub use super::circuit::{
    SurfaceBoolProjection, SurfaceDiffCircuits, compile_surface_bool_projection,
    compile_surface_diff_circuits,
};
use super::ast::{Operand, SurfaceAtom, SurfaceExpr};
use super::proposal::SurfaceIrProposal;
use crate::cir::descriptor::fmt_smt_int;
use crate::cir::{CmpOp, SpecFrameDescriptor};

/// Directly evaluate a `SurfaceAtom` in its original orientation without flipping or lowering.
pub fn eval_surface_atom(
    atom: &SurfaceAtom,
    desc: &SpecFrameDescriptor,
    obs: &BTreeMap<String, SmtVal>,
) -> Result<bool, String> {
    let _ = atom.normalize_to_descriptor(desc)?;
    let lv = resolve_operand(&atom.lhs, desc, obs)?;
    let rv = resolve_operand(&atom.rhs, desc, obs)?;
    match (lv, rv) {
        (SmtVal::Bool(a), SmtVal::Bool(b)) => eval_bool_cmp(a, atom.op, b),
        (SmtVal::Int(a), SmtVal::Int(b)) => Ok(match atom.op {
            CmpOp::Lt => a < b,
            CmpOp::Le => a <= b,
            CmpOp::Gt => a > b,
            CmpOp::Ge => a >= b,
            CmpOp::Eq => a == b,
            CmpOp::Ne => a != b,
        }),
        (SmtVal::Bool(b), SmtVal::Int(n)) if n == 0 || n == 1 => eval_bool_cmp(b, atom.op, n == 1),
        (SmtVal::Int(n), SmtVal::Bool(b)) if n == 0 || n == 1 => eval_bool_cmp(n == 1, atom.op, b),
        _ => Err("operand sort mismatch during direct SurfaceAtom evaluation".into()),
    }
}

fn eval_bool_cmp(a: bool, op: CmpOp, b: bool) -> Result<bool, String> {
    match op {
        CmpOp::Eq => Ok(a == b),
        CmpOp::Ne => Ok(a != b),
        _ => Err(format!("invalid boolean operator '{}'", op.as_str())),
    }
}

fn resolve_operand(
    op: &Operand,
    desc: &SpecFrameDescriptor,
    obs: &BTreeMap<String, SmtVal>,
) -> Result<SmtVal, String> {
    match op {
        Operand::Var { name } => {
            let spec = desc.var(name).ok_or_else(|| format!("unknown variable '{name}'"))?;
            let val = obs.get(name).ok_or_else(|| format!("valuation missing variable '{name}'"))?;
            if !spec.validate_smt_val(val) {
                return Err(format!("valuation for '{name}' out of frame domain"));
            }
            Ok(val.clone())
        }
        Operand::Int { value } => Ok(SmtVal::Int(*value)),
        Operand::Bool { value } => Ok(SmtVal::Bool(*value)),
    }
}

/// Directly evaluate a `SurfaceExpr` recursively (zero DNF lowering).
pub fn eval_surface_expr(
    expr: &SurfaceExpr,
    desc: &SpecFrameDescriptor,
    obs: &BTreeMap<String, SmtVal>,
) -> Result<bool, String> {
    match expr {
        SurfaceExpr::Const { value } => Ok(*value),
        SurfaceExpr::Atom { atom } => eval_surface_atom(atom, desc, obs),
        SurfaceExpr::Not { expr } => Ok(!eval_surface_expr(expr, desc, obs)?),
        SurfaceExpr::And { items } => {
            for item in items {
                if !eval_surface_expr(item, desc, obs)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        SurfaceExpr::Or { items } => {
            for item in items {
                if eval_surface_expr(item, desc, obs)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        SurfaceExpr::Xor { lhs, rhs } => {
            Ok(eval_surface_expr(lhs, desc, obs)? ^ eval_surface_expr(rhs, desc, obs)?)
        }
        SurfaceExpr::Implies { antecedent, consequent } => {
            Ok(!eval_surface_expr(antecedent, desc, obs)? || eval_surface_expr(consequent, desc, obs)?)
        }
        SurfaceExpr::Unless { main, exception, biconditional } => {
            let m = eval_surface_expr(main, desc, obs)?;
            let ex = eval_surface_expr(exception, desc, obs)?;
            Ok(if *biconditional { m ^ ex } else { m || ex })
        }
    }
}

/// Direct pure-Rust evaluation of `guard(u) => rule(u)` returning `(guard, rule, overall)`.
pub fn eval_surface_ir_parts(
    prop: &SurfaceIrProposal,
    desc: &SpecFrameDescriptor,
    obs: &BTreeMap<String, SmtVal>,
) -> Result<(bool, bool, bool), String> {
    desc.validate()?;
    prop.verify_frame_digest(desc)?;
    let g = match &prop.guard {
        Some(ge) => eval_surface_expr(ge, desc, obs)?,
        None => true,
    };
    let r = eval_surface_expr(&prop.rule, desc, obs)?;
    Ok((g, r, !g || r))
}

/// Direct pure-Rust evaluation of `SurfaceIrProposal` (`guard => rule`) without any DNF lowering.
pub fn eval_surface_ir(
    prop: &SurfaceIrProposal,
    desc: &SpecFrameDescriptor,
    obs: &BTreeMap<String, SmtVal>,
) -> Result<bool, String> {
    Ok(eval_surface_ir_parts(prop, desc, obs)?.2)
}

/// Encode a `SurfaceExpr` directly to SMT-LIB2 without DNF expansion.
pub fn surface_expr_to_smt2(expr: &SurfaceExpr, desc: &SpecFrameDescriptor) -> Result<String, String> {
    match expr {
        SurfaceExpr::Const { value } => Ok(if *value { "true".into() } else { "false".into() }),
        SurfaceExpr::Atom { atom } => surface_atom_to_smt2(atom, desc),
        SurfaceExpr::Not { expr } => Ok(format!("(not {})", surface_expr_to_smt2(expr, desc)?)),
        SurfaceExpr::And { items } => encode_nary("and", "true", items, desc),
        SurfaceExpr::Or { items } => encode_nary("or", "false", items, desc),
        SurfaceExpr::Xor { lhs, rhs } => Ok(format!(
            "(xor {} {})",
            surface_expr_to_smt2(lhs, desc)?,
            surface_expr_to_smt2(rhs, desc)?
        )),
        SurfaceExpr::Implies { antecedent, consequent } => Ok(format!(
            "(=> {} {})",
            surface_expr_to_smt2(antecedent, desc)?,
            surface_expr_to_smt2(consequent, desc)?
        )),
        SurfaceExpr::Unless { main, exception, biconditional } => {
            let m = surface_expr_to_smt2(main, desc)?;
            let ex = surface_expr_to_smt2(exception, desc)?;
            Ok(if *biconditional { format!("(xor {m} {ex})") } else { format!("(or {m} {ex})") })
        }
    }
}

fn encode_nary(
    op: &str,
    empty: &str,
    items: &[SurfaceExpr],
    desc: &SpecFrameDescriptor,
) -> Result<String, String> {
    match items.len() {
        0 => Ok(empty.into()),
        1 => surface_expr_to_smt2(&items[0], desc),
        _ => {
            let parts = items.iter().map(|e| surface_expr_to_smt2(e, desc)).collect::<Result<Vec<_>, _>>()?;
            Ok(format!("({op} {})", parts.join(" ")))
        }
    }
}

fn surface_atom_to_smt2(atom: &SurfaceAtom, desc: &SpecFrameDescriptor) -> Result<String, String> {
    let norm = atom.normalize_to_descriptor(desc)?;
    if desc.var(&norm.var).is_some_and(|v| v.is_bool()) {
        return norm.to_smt2(desc);
    }
    let ls = operand_to_smt2(&atom.lhs);
    let rs = operand_to_smt2(&atom.rhs);
    Ok(match atom.op {
        CmpOp::Lt => format!("(< {ls} {rs})"),
        CmpOp::Le => format!("(<= {ls} {rs})"),
        CmpOp::Gt => format!("(> {ls} {rs})"),
        CmpOp::Ge => format!("(>= {ls} {rs})"),
        CmpOp::Eq => format!("(= {ls} {rs})"),
        CmpOp::Ne => format!("(not (= {ls} {rs}))"),
    })
}

fn operand_to_smt2(op: &Operand) -> String {
    match op {
        Operand::Var { name } => name.clone(),
        Operand::Int { value } => fmt_smt_int(*value),
        Operand::Bool { value } => if *value { "true" } else { "false" }.into(),
    }
}

/// Encode a `SurfaceIrProposal` (`guard => rule`) directly to SMT-LIB2.
pub fn surface_proposal_to_smt2(
    prop: &SurfaceIrProposal,
    desc: &SpecFrameDescriptor,
) -> Result<String, String> {
    desc.validate()?;
    prop.verify_frame_digest(desc)?;
    let rule = surface_expr_to_smt2(&prop.rule, desc)?;
    match &prop.guard {
        Some(g) => Ok(format!("(=> {} {rule})", surface_expr_to_smt2(g, desc)?)),
        None => Ok(rule),
    }
}
