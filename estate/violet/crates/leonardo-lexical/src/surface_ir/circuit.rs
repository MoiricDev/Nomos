//! Bounded `BoolCircuit` compilation for `SurfaceIR` semantic checking even on DNF overflow.
#![forbid(unsafe_code)]

use leonardo_verify::circuit::{BoolCircuit, GateOp};

use super::ast::{SurfaceExpr, SurfaceLimits};
use super::proposal::SurfaceIrProposal;
use crate::cir::descriptor_proj::{
    compile_desc_atom_gate, compile_domain_circuit, ensure_non_empty_atoms, push_gate,
    register_atom,
};
use crate::cir::{DescriptorAtom, SpecFrameDescriptor};

/// Shared bounded `BoolCircuit` projection for a single `SurfaceIrProposal`.
pub struct SurfaceBoolProjection {
    pub atoms: Vec<DescriptorAtom>,
    pub d_circuit: BoolCircuit,
    pub guard_circuit: BoolCircuit,
    pub rule_circuit: BoolCircuit,
    pub spec_circuit: BoolCircuit,
}

/// Shared bounded `BoolCircuit` differential bundle comparing two `SurfaceIrProposal`s via Varisat.
pub struct SurfaceDiffCircuits {
    pub atoms: Vec<DescriptorAtom>,
    pub d_circuit: BoolCircuit,
    pub lhs_circuit: BoolCircuit,
    pub rhs_circuit: BoolCircuit,
}

pub fn compile_surface_bool_projection(
    prop: &SurfaceIrProposal,
    desc: &SpecFrameDescriptor,
    limits: &SurfaceLimits,
) -> Result<SurfaceBoolProjection, String> {
    desc.validate()?;
    prop.verify_frame_digest(desc)?;
    prop.validate_bounds(limits)?;
    let mut atoms = Vec::new();
    if let Some(g) = &prop.guard {
        collect_surface_atoms(g, desc, &mut atoms)?;
    }
    collect_surface_atoms(&prop.rule, desc, &mut atoms)?;
    ensure_non_empty_atoms(desc, &mut atoms);
    let d_circuit = compile_domain_circuit(desc, &atoms)?;
    let guard_circuit = compile_opt_expr_circuit(prop.guard.as_ref(), true, desc, &atoms)?;
    let rule_circuit = compile_expr_circuit(&prop.rule, desc, &atoms)?;
    let spec_circuit = compile_proposal_circuit(prop, desc, &atoms)?;
    Ok(SurfaceBoolProjection { atoms, d_circuit, guard_circuit, rule_circuit, spec_circuit })
}

pub fn compile_surface_diff_circuits(
    lhs: &SurfaceIrProposal,
    rhs: &SurfaceIrProposal,
    desc: &SpecFrameDescriptor,
    limits: &SurfaceLimits,
) -> Result<SurfaceDiffCircuits, String> {
    desc.validate()?;
    lhs.verify_frame_digest(desc)?;
    rhs.verify_frame_digest(desc)?;
    lhs.validate_bounds(limits)?;
    rhs.validate_bounds(limits)?;
    let mut atoms = Vec::new();
    for p in [lhs, rhs] {
        if let Some(g) = &p.guard {
            collect_surface_atoms(g, desc, &mut atoms)?;
        }
        collect_surface_atoms(&p.rule, desc, &mut atoms)?;
    }
    ensure_non_empty_atoms(desc, &mut atoms);
    let d_circuit = compile_domain_circuit(desc, &atoms)?;
    let lhs_circuit = compile_proposal_circuit(lhs, desc, &atoms)?;
    let rhs_circuit = compile_proposal_circuit(rhs, desc, &atoms)?;
    Ok(SurfaceDiffCircuits { atoms, d_circuit, lhs_circuit, rhs_circuit })
}

fn collect_surface_atoms(
    expr: &SurfaceExpr,
    desc: &SpecFrameDescriptor,
    atoms: &mut Vec<DescriptorAtom>,
) -> Result<(), String> {
    match expr {
        SurfaceExpr::Const { .. } => Ok(()),
        SurfaceExpr::Atom { atom } => {
            let norm = atom.normalize_to_descriptor(desc)?;
            let _ = register_atom(desc, &norm, atoms)?;
            Ok(())
        }
        SurfaceExpr::Not { expr } => collect_surface_atoms(expr, desc, atoms),
        SurfaceExpr::And { items } | SurfaceExpr::Or { items } => {
            for item in items {
                collect_surface_atoms(item, desc, atoms)?;
            }
            Ok(())
        }
        SurfaceExpr::Xor { lhs, rhs }
        | SurfaceExpr::Implies { antecedent: lhs, consequent: rhs }
        | SurfaceExpr::Unless { main: lhs, exception: rhs, .. } => {
            collect_surface_atoms(lhs, desc, atoms)?;
            collect_surface_atoms(rhs, desc, atoms)
        }
    }
}

fn compile_opt_expr_circuit(
    expr: Option<&SurfaceExpr>,
    default_val: bool,
    desc: &SpecFrameDescriptor,
    atoms: &[DescriptorAtom],
) -> Result<BoolCircuit, String> {
    match expr {
        Some(e) => compile_expr_circuit(e, desc, atoms),
        None => Ok(BoolCircuit {
            num_public: atoms.len(),
            gates: vec![GateOp::Const(default_val)],
            output_gate: 0,
        }),
    }
}

fn compile_expr_circuit(
    expr: &SurfaceExpr,
    desc: &SpecFrameDescriptor,
    atoms: &[DescriptorAtom],
) -> Result<BoolCircuit, String> {
    let mut gates = Vec::new();
    let out = emit_expr_gate(&mut gates, expr, desc, atoms)?;
    Ok(BoolCircuit { num_public: atoms.len(), gates, output_gate: out })
}

fn compile_proposal_circuit(
    prop: &SurfaceIrProposal,
    desc: &SpecFrameDescriptor,
    atoms: &[DescriptorAtom],
) -> Result<BoolCircuit, String> {
    let mut gates = Vec::new();
    let g_wire = match &prop.guard {
        Some(g) => emit_expr_gate(&mut gates, g, desc, atoms)?,
        None => push_gate(&mut gates, GateOp::Const(true)),
    };
    let r_wire = emit_expr_gate(&mut gates, &prop.rule, desc, atoms)?;
    let out = push_gate(&mut gates, GateOp::Implies(g_wire, r_wire));
    Ok(BoolCircuit { num_public: atoms.len(), gates, output_gate: out })
}

fn emit_expr_gate(
    gates: &mut Vec<GateOp>,
    expr: &SurfaceExpr,
    desc: &SpecFrameDescriptor,
    atoms: &[DescriptorAtom],
) -> Result<usize, String> {
    match expr {
        SurfaceExpr::Const { value } => Ok(push_gate(gates, GateOp::Const(*value))),
        SurfaceExpr::Atom { atom } => {
            let norm = atom.normalize_to_descriptor(desc)?;
            compile_desc_atom_gate(gates, desc, &norm, atoms)
        }
        SurfaceExpr::Not { expr } => {
            let w = emit_expr_gate(gates, expr, desc, atoms)?;
            Ok(push_gate(gates, GateOp::Not(w)))
        }
        SurfaceExpr::And { items } => emit_fold(gates, items, true, true, desc, atoms),
        SurfaceExpr::Or { items } => emit_fold(gates, items, false, false, desc, atoms),
        SurfaceExpr::Xor { lhs, rhs } => {
            let a = emit_expr_gate(gates, lhs, desc, atoms)?;
            let b = emit_expr_gate(gates, rhs, desc, atoms)?;
            Ok(push_gate(gates, GateOp::Xor(a, b)))
        }
        SurfaceExpr::Implies { antecedent, consequent } => {
            let a = emit_expr_gate(gates, antecedent, desc, atoms)?;
            let b = emit_expr_gate(gates, consequent, desc, atoms)?;
            Ok(push_gate(gates, GateOp::Implies(a, b)))
        }
        SurfaceExpr::Unless { main, exception, biconditional } => {
            let m = emit_expr_gate(gates, main, desc, atoms)?;
            let ex = emit_expr_gate(gates, exception, desc, atoms)?;
            Ok(if *biconditional {
                push_gate(gates, GateOp::Xor(m, ex))
            } else {
                push_gate(gates, GateOp::Or(m, ex))
            })
        }
    }
}

fn emit_fold(
    gates: &mut Vec<GateOp>,
    items: &[SurfaceExpr],
    empty_const: bool,
    is_and: bool,
    desc: &SpecFrameDescriptor,
    atoms: &[DescriptorAtom],
) -> Result<usize, String> {
    if items.is_empty() {
        return Ok(push_gate(gates, GateOp::Const(empty_const)));
    }
    let mut acc = emit_expr_gate(gates, &items[0], desc, atoms)?;
    for it in &items[1..] {
        let w = emit_expr_gate(gates, it, desc, atoms)?;
        acc = push_gate(gates, if is_and { GateOp::And(acc, w) } else { GateOp::Or(acc, w) });
    }
    Ok(acc)
}
