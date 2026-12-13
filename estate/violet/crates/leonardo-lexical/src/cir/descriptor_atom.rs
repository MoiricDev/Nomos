//! Generic `SpecFrameDescriptor` atoms and DNF proposals with SMT-LIB2 and legacy wire parity.
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use leonardo_verify::z3_adapter::{SmtSpec, SmtVal};
use serde::{Deserialize, Serialize};

use super::descriptor::{BijectiveRename, SpecFrameDescriptor, fmt_smt_int};
use super::{CirAtom, CirProposal, CmpOp, ProposalStatus, VarName};

/// Descriptor-parameterized single comparison `var <op> val`.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub struct DescriptorAtom {
    pub var: String,
    pub op: CmpOp,
    pub val: i64,
}

impl DescriptorAtom {
    pub fn new(var: impl Into<String>, op: CmpOp, val: i64) -> Self {
        Self { var: var.into(), op, val }
    }

    pub fn bool_is(var: impl Into<String>, b: bool) -> Self {
        Self { var: var.into(), op: CmpOp::Eq, val: i64::from(b) }
    }

    pub fn from_legacy(a: CirAtom) -> Self {
        Self { var: a.var.as_str().to_string(), op: a.op, val: a.val }
    }

    pub fn to_legacy(&self) -> Result<CirAtom, String> {
        let var = VarName::ALL
            .iter()
            .copied()
            .find(|v| v.as_str() == self.var)
            .ok_or_else(|| format!("variable '{}' is not in legacy VarName", self.var))?;
        let atom = CirAtom::new(var, self.op, self.val);
        atom.validate()?;
        Ok(atom)
    }

    pub fn validate(&self, desc: &SpecFrameDescriptor) -> Result<(), String> {
        let spec = desc
            .var(&self.var)
            .ok_or_else(|| format!("unknown variable '{}' for frame '{}'", self.var, desc.frame_id))?;
        spec.validate_op(self.op)?;
        spec.validate_const(self.val)?;
        Ok(())
    }

    pub fn negate(&self, desc: &SpecFrameDescriptor) -> Result<Self, String> {
        let spec = desc
            .var(&self.var)
            .ok_or_else(|| format!("unknown variable '{}'", self.var))?;
        if spec.is_bool() {
            let cur = match self.op {
                CmpOp::Eq => self.val == 1,
                CmpOp::Ne => self.val == 0,
                _ => return Err(format!("invalid bool op '{}'", self.op.as_str())),
            };
            Ok(Self::bool_is(&self.var, !cur))
        } else {
            Ok(Self { var: self.var.clone(), op: self.op.negate(), val: self.val })
        }
    }

    pub fn rename(&self, mapping: &BijectiveRename) -> Result<Self, String> {
        Ok(Self { var: mapping.rename_var(&self.var)?, op: self.op, val: self.val })
    }

    pub fn eval(&self, desc: &SpecFrameDescriptor, obs: &BTreeMap<String, SmtVal>) -> Result<bool, String> {
        self.validate(desc)?;
        let val = obs
            .get(&self.var)
            .ok_or_else(|| format!("valuation missing variable '{}'", self.var))?;
        let spec = desc.var(&self.var).expect("validated");
        if !spec.validate_smt_val(val) {
            return Err(format!("valuation for '{}' violates frame domain", self.var));
        }
        Ok(match val {
            SmtVal::Bool(b) => {
                let target = self.val != 0;
                match self.op {
                    CmpOp::Eq => *b == target,
                    CmpOp::Ne => *b != target,
                    _ => false,
                }
            }
            SmtVal::Int(n) => eval_int_cmp(*n, self.op, self.val),
        })
    }

    pub fn to_smt2(&self, desc: &SpecFrameDescriptor) -> Result<String, String> {
        self.validate(desc)?;
        let spec = desc.var(&self.var).expect("validated");
        if spec.is_bool() {
            let want_true = match self.op {
                CmpOp::Eq => self.val == 1,
                CmpOp::Ne => self.val == 0,
                _ => false,
            };
            return Ok(if want_true { self.var.clone() } else { format!("(not {})", self.var) });
        }
        let val_s = fmt_smt_int(self.val);
        Ok(match self.op {
            CmpOp::Lt => format!("(< {} {val_s})", self.var),
            CmpOp::Le => format!("(<= {} {val_s})", self.var),
            CmpOp::Gt => format!("(> {} {val_s})", self.var),
            CmpOp::Ge => format!("(>= {} {val_s})", self.var),
            CmpOp::Eq => format!("(= {} {val_s})", self.var),
            CmpOp::Ne => format!("(not (= {} {val_s}))", self.var),
        })
    }
}

/// Descriptor-parameterized DNF proposal mirroring `CirProposal` over any `SpecFrameDescriptor`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DescriptorProposal {
    pub status: ProposalStatus,
    pub frame_digest: String,
    pub precondition: Vec<DescriptorAtom>,
    pub rule_dnf: Vec<Vec<DescriptorAtom>>,
}

impl DescriptorProposal {
    pub fn from_legacy(p: &CirProposal, desc: &SpecFrameDescriptor) -> Self {
        Self {
            status: p.status,
            frame_digest: desc.digest_hex(),
            precondition: p.precondition.iter().copied().map(DescriptorAtom::from_legacy).collect(),
            rule_dnf: p
                .rule_dnf
                .iter()
                .map(|c| c.iter().copied().map(DescriptorAtom::from_legacy).collect())
                .collect(),
        }
    }

    pub fn to_legacy(&self) -> Result<CirProposal, String> {
        let precondition = self
            .precondition
            .iter()
            .map(DescriptorAtom::to_legacy)
            .collect::<Result<Vec<_>, _>>()?;
        let rule_dnf = self
            .rule_dnf
            .iter()
            .map(|c| c.iter().map(DescriptorAtom::to_legacy).collect::<Result<Vec<_>, _>>())
            .collect::<Result<Vec<_>, _>>()?;
        let prop = CirProposal { status: self.status, precondition, rule_dnf };
        prop.validate()?;
        Ok(prop)
    }

    pub fn eval_spec(&self, desc: &SpecFrameDescriptor, obs: &BTreeMap<String, SmtVal>) -> Result<bool, String> {
        for a in &self.precondition {
            if !a.eval(desc, obs)? {
                return Ok(true);
            }
        }
        for clause in &self.rule_dnf {
            let mut clause_ok = true;
            for a in clause {
                if !a.eval(desc, obs)? {
                    clause_ok = false;
                    break;
                }
            }
            if clause_ok {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn spec_smt2(&self, desc: &SpecFrameDescriptor) -> Result<String, String> {
        let pre = conj_desc_smt2(&self.precondition, desc)?;
        let rule = dnf_desc_smt2(&self.rule_dnf, desc)?;
        if self.precondition.is_empty() { Ok(rule) } else { Ok(format!("(=> {pre} {rule})")) }
    }

    pub fn build_diff_smt_spec(old: &Self, new: &Self, desc: &SpecFrameDescriptor) -> Result<SmtSpec, String> {
        Ok(SmtSpec {
            public_vars: desc.smt_vars(),
            aux_decls: String::new(),
            domain_expr: desc.domain_smt2(),
            old_expr: old.spec_smt2(desc)?,
            new_expr: new.spec_smt2(desc)?,
        })
    }
}

pub(crate) fn eval_int_cmp(n: i64, op: CmpOp, rhs: i64) -> bool {
    match op {
        CmpOp::Lt => n < rhs,
        CmpOp::Le => n <= rhs,
        CmpOp::Gt => n > rhs,
        CmpOp::Ge => n >= rhs,
        CmpOp::Eq => n == rhs,
        CmpOp::Ne => n != rhs,
    }
}

fn conj_desc_smt2(atoms: &[DescriptorAtom], desc: &SpecFrameDescriptor) -> Result<String, String> {
    match atoms.len() {
        0 => Ok("true".into()),
        1 => atoms[0].to_smt2(desc),
        _ => {
            let parts = atoms.iter().map(|a| a.to_smt2(desc)).collect::<Result<Vec<_>, _>>()?;
            Ok(format!("(and {})", parts.join(" ")))
        }
    }
}

fn dnf_desc_smt2(clauses: &[Vec<DescriptorAtom>], desc: &SpecFrameDescriptor) -> Result<String, String> {
    match clauses.len() {
        0 => Ok("false".into()),
        1 => conj_desc_smt2(&clauses[0], desc),
        _ => {
            let parts = clauses.iter().map(|c| conj_desc_smt2(c, desc)).collect::<Result<Vec<_>, _>>()?;
            Ok(format!("(or {})", parts.join(" ")))
        }
    }
}
