//! Definitional Boolean-circuit projection for Varisat + varisat-checker differential queries.

use std::collections::BTreeSet;

use leonardo_verify::circuit::{BoolCircuit, GateOp};

use super::{CirAtom, CirProposal, CmpOp, VarName};

/// Exact per-scalar finite-domain Boolean circuits `(D, O, N)` for `DifferentialEngine`.
///
/// Groups all atoms belonging to the same integer `VarName` (`|domain| <= 101`) and disjoins all
/// attainable scalar bit-patterns `v in lo..=hi`, guaranteeing
/// `D_bool(b) <=> exists u in D(u), tau(u) = b` even under `==` / `!=` punctured intervals.
pub struct BoolProjection {
    pub atoms: Vec<CirAtom>,
    pub d_circuit: BoolCircuit,
    pub o_circuit: BoolCircuit,
    pub n_circuit: BoolCircuit,
}

impl BoolProjection {
    pub fn compile(old: &CirProposal, new: &CirProposal) -> Self {
        let mut atoms: Vec<CirAtom> = Vec::new();
        let mut push_atom = |a: CirAtom| {
            let norm = normalize_atom_for_bool(a);
            if !atoms.contains(&norm) {
                atoms.push(norm);
            }
        };
        for a in &old.precondition {
            push_atom(*a);
        }
        for c in &old.rule_dnf {
            for a in c {
                push_atom(*a);
            }
        }
        for a in &new.precondition {
            push_atom(*a);
        }
        for c in &new.rule_dnf {
            for a in c {
                push_atom(*a);
            }
        }
        if atoms.is_empty() {
            atoms.push(CirAtom::bool_is(VarName::Mfa, true));
        }
        let num_public = atoms.len();

        // Build exact per-variable finite-domain bit-pattern projection D_bool(b).
        let mut d_gates: Vec<GateOp> = Vec::new();
        let mut conj_wire = push_gate(&mut d_gates, GateOp::Const(true));
        for var in VarName::ALL {
            if var.is_bool() {
                continue;
            }
            let idxs: Vec<usize> = atoms
                .iter()
                .enumerate()
                .filter(|(_, a)| a.var == var)
                .map(|(i, _)| i)
                .collect();
            if idxs.is_empty() {
                continue;
            }
            let (lo, hi) = var.domain_bounds();
            let mut patterns: BTreeSet<Vec<bool>> = BTreeSet::new();
            for v in lo..=hi {
                patterns.insert(idxs.iter().map(|&idx| eval_scalar(atoms[idx], v)).collect());
            }
            if idxs.len() == 1 && patterns.len() == 2 {
                continue;
            }
            let var_wire = compile_attainable_patterns(&mut d_gates, &idxs, &patterns);
            conj_wire = push_gate(&mut d_gates, GateOp::And(conj_wire, var_wire));
        }
        let d_circuit = BoolCircuit {
            num_public,
            gates: d_gates,
            output_gate: conj_wire,
        };
        let o_circuit = compile_proposal_circuit(old, &atoms);
        let n_circuit = compile_proposal_circuit(new, &atoms);
        Self {
            atoms,
            d_circuit,
            o_circuit,
            n_circuit,
        }
    }
}

fn compile_attainable_patterns(
    gates: &mut Vec<GateOp>,
    idxs: &[usize],
    patterns: &BTreeSet<Vec<bool>>,
) -> usize {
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

fn normalize_atom_for_bool(a: CirAtom) -> CirAtom {
    if a.var.is_bool() {
        CirAtom::bool_is(a.var, true)
    } else {
        a
    }
}

fn eval_scalar(a: CirAtom, v: i64) -> bool {
    match a.op {
        CmpOp::Lt => v < a.val,
        CmpOp::Le => v <= a.val,
        CmpOp::Gt => v > a.val,
        CmpOp::Ge => v >= a.val,
        CmpOp::Eq => v == a.val,
        CmpOp::Ne => v != a.val,
    }
}

fn push_gate(gates: &mut Vec<GateOp>, op: GateOp) -> usize {
    let idx = gates.len();
    gates.push(op);
    idx
}

fn compile_atom_gate(gates: &mut Vec<GateOp>, a: CirAtom, atoms: &[CirAtom]) -> usize {
    let norm = normalize_atom_for_bool(a);
    let idx = atoms.iter().position(|x| *x == norm).expect("atom registered");
    let w = push_gate(gates, GateOp::Input { public_idx: idx });
    if a.var.is_bool() {
        let want_true = match a.op {
            CmpOp::Eq => a.val == 1,
            CmpOp::Ne => a.val == 0,
            _ => false,
        };
        if want_true {
            w
        } else {
            push_gate(gates, GateOp::Not(w))
        }
    } else {
        w
    }
}

fn compile_conj_gates(gates: &mut Vec<GateOp>, list: &[CirAtom], atoms: &[CirAtom]) -> usize {
    if list.is_empty() {
        return push_gate(gates, GateOp::Const(true));
    }
    let mut acc = compile_atom_gate(gates, list[0], atoms);
    for &a in &list[1..] {
        let w = compile_atom_gate(gates, a, atoms);
        acc = push_gate(gates, GateOp::And(acc, w));
    }
    acc
}

fn compile_proposal_circuit(p: &CirProposal, atoms: &[CirAtom]) -> BoolCircuit {
    let mut gates = Vec::new();
    let pre = compile_conj_gates(&mut gates, &p.precondition, atoms);
    let rule = if p.rule_dnf.is_empty() {
        push_gate(&mut gates, GateOp::Const(false))
    } else {
        let mut acc = compile_conj_gates(&mut gates, &p.rule_dnf[0], atoms);
        for clause in &p.rule_dnf[1..] {
            let cw = compile_conj_gates(&mut gates, clause, atoms);
            acc = push_gate(&mut gates, GateOp::Or(acc, cw));
        }
        acc
    };
    let out = push_gate(&mut gates, GateOp::Implies(pre, rule));
    BoolCircuit {
        num_public: atoms.len(),
        gates,
        output_gate: out,
    }
}
