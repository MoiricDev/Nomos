//! Finite-domain `BoolCircuit` projection for arbitrary `SpecFrameDescriptor`s.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use leonardo_verify::circuit::{BoolCircuit, GateOp};

use super::CmpOp;
use super::descriptor::{DomainVarKind, SpecFrameDescriptor};
use super::descriptor_atom::{DescriptorAtom, DescriptorProposal, eval_int_cmp};

/// Finite-domain Boolean circuit projection for arbitrary `SpecFrameDescriptor`s.
pub struct DescriptorBoolProjection {
    pub atoms: Vec<DescriptorAtom>,
    pub d_circuit: BoolCircuit,
    pub o_circuit: BoolCircuit,
    pub n_circuit: BoolCircuit,
}

impl DescriptorBoolProjection {
    pub fn compile(
        desc: &SpecFrameDescriptor,
        old: &DescriptorProposal,
        new: &DescriptorProposal,
    ) -> Result<Self, String> {
        desc.validate()?;
        let mut atoms = Vec::new();
        for a in old
            .precondition
            .iter()
            .chain(old.rule_dnf.iter().flatten())
            .chain(new.precondition.iter())
            .chain(new.rule_dnf.iter().flatten())
        {
            register_atom(desc, a, &mut atoms)?;
        }
        ensure_non_empty_atoms(desc, &mut atoms);
        let d_circuit = compile_domain_circuit(desc, &atoms)?;
        let o_circuit = compile_desc_proposal_circuit(desc, old, &atoms)?;
        let n_circuit = compile_desc_proposal_circuit(desc, new, &atoms)?;
        Ok(Self { atoms, d_circuit, o_circuit, n_circuit })
    }
}

pub(crate) fn normalize_desc_atom(
    desc: &SpecFrameDescriptor,
    a: &DescriptorAtom,
) -> Result<DescriptorAtom, String> {
    a.validate(desc)?;
    if desc.var(&a.var).is_some_and(|v| v.is_bool()) {
        Ok(DescriptorAtom::bool_is(&a.var, true))
    } else {
        Ok(a.clone())
    }
}

pub(crate) fn register_atom(
    desc: &SpecFrameDescriptor,
    a: &DescriptorAtom,
    atoms: &mut Vec<DescriptorAtom>,
) -> Result<usize, String> {
    let norm = normalize_desc_atom(desc, a)?;
    if let Some(pos) = atoms.iter().position(|x| *x == norm) {
        Ok(pos)
    } else {
        atoms.push(norm);
        Ok(atoms.len() - 1)
    }
}

pub(crate) fn ensure_non_empty_atoms(desc: &SpecFrameDescriptor, atoms: &mut Vec<DescriptorAtom>) {
    if atoms.is_empty()
        && let Some(first) = desc.variables.first()
    {
        let fallback = if first.is_bool() {
            DescriptorAtom::bool_is(&first.name, true)
        } else {
            let (lo, _) = first.bounds();
            DescriptorAtom::new(&first.name, CmpOp::Ge, lo)
        };
        atoms.push(fallback);
    }
}

pub(crate) fn compile_domain_circuit(
    desc: &SpecFrameDescriptor,
    atoms: &[DescriptorAtom],
) -> Result<BoolCircuit, String> {
    desc.validate()?;
    let mut gates = Vec::new();
    let mut conj = push_gate(&mut gates, GateOp::Const(true));
    for var in &desc.variables {
        let DomainVarKind::BoundedInt { min, max } = var.kind else { continue };
        let idxs: Vec<usize> = atoms
            .iter()
            .enumerate()
            .filter(|(_, a)| a.var == var.name)
            .map(|(i, _)| i)
            .collect();
        if idxs.is_empty() {
            continue;
        }
        let mut patterns: BTreeSet<Vec<bool>> = BTreeSet::new();
        for v in min..=max {
            patterns.insert(
                idxs.iter()
                    .map(|&idx| eval_int_cmp(v, atoms[idx].op, atoms[idx].val))
                    .collect(),
            );
        }
        if idxs.len() == 1 && patterns.len() == 2 {
            continue;
        }
        let var_wire = compile_patterns(&mut gates, &idxs, &patterns);
        conj = push_gate(&mut gates, GateOp::And(conj, var_wire));
    }
    Ok(BoolCircuit { num_public: atoms.len(), gates, output_gate: conj })
}

pub(crate) fn compile_desc_atom_gate(
    gates: &mut Vec<GateOp>,
    desc: &SpecFrameDescriptor,
    a: &DescriptorAtom,
    atoms: &[DescriptorAtom],
) -> Result<usize, String> {
    let norm = normalize_desc_atom(desc, a)?;
    let idx = atoms
        .iter()
        .position(|x| *x == norm)
        .ok_or_else(|| format!("unregistered atom '{}'", a.var))?;
    let w = push_gate(gates, GateOp::Input { public_idx: idx });
    if desc.var(&a.var).is_some_and(|v| v.is_bool()) {
        let want_true = match a.op {
            CmpOp::Eq => a.val == 1,
            CmpOp::Ne => a.val == 0,
            _ => false,
        };
        Ok(if want_true { w } else { push_gate(gates, GateOp::Not(w)) })
    } else {
        Ok(w)
    }
}

fn compile_patterns(gates: &mut Vec<GateOp>, idxs: &[usize], patterns: &BTreeSet<Vec<bool>>) -> usize {
    let mut disj: Option<usize> = None;
    for pat in patterns {
        let mut term: Option<usize> = None;
        for (&pub_idx, &bit) in idxs.iter().zip(pat.iter()) {
            let w = push_gate(gates, GateOp::Input { public_idx: pub_idx });
            let lit = if bit { w } else { push_gate(gates, GateOp::Not(w)) };
            term = Some(match term {
                None => lit,
                Some(acc) => push_gate(gates, GateOp::And(acc, lit)),
            });
        }
        let clause = term.unwrap_or_else(|| push_gate(gates, GateOp::Const(true)));
        disj = Some(match disj {
            None => clause,
            Some(acc) => push_gate(gates, GateOp::Or(acc, clause)),
        });
    }
    disj.unwrap_or_else(|| push_gate(gates, GateOp::Const(false)))
}

fn compile_desc_proposal_circuit(
    desc: &SpecFrameDescriptor,
    p: &DescriptorProposal,
    atoms: &[DescriptorAtom],
) -> Result<BoolCircuit, String> {
    let mut gates = Vec::new();
    let pre = compile_conj(&mut gates, desc, &p.precondition, atoms)?;
    let rule = if p.rule_dnf.is_empty() {
        push_gate(&mut gates, GateOp::Const(false))
    } else {
        let mut acc = compile_conj(&mut gates, desc, &p.rule_dnf[0], atoms)?;
        for c in &p.rule_dnf[1..] {
            let cw = compile_conj(&mut gates, desc, c, atoms)?;
            acc = push_gate(&mut gates, GateOp::Or(acc, cw));
        }
        acc
    };
    let out = push_gate(&mut gates, GateOp::Implies(pre, rule));
    Ok(BoolCircuit { num_public: atoms.len(), gates, output_gate: out })
}

fn compile_conj(
    gates: &mut Vec<GateOp>,
    desc: &SpecFrameDescriptor,
    list: &[DescriptorAtom],
    atoms: &[DescriptorAtom],
) -> Result<usize, String> {
    if list.is_empty() {
        return Ok(push_gate(gates, GateOp::Const(true)));
    }
    let mut acc = compile_desc_atom_gate(gates, desc, &list[0], atoms)?;
    for a in &list[1..] {
        let w = compile_desc_atom_gate(gates, desc, a, atoms)?;
        acc = push_gate(gates, GateOp::And(acc, w));
    }
    Ok(acc)
}

pub(crate) fn push_gate(gates: &mut Vec<GateOp>, op: GateOp) -> usize {
    let idx = gates.len();
    gates.push(op);
    idx
}
