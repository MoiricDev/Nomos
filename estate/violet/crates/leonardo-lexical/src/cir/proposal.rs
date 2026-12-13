//! CIR proposal container and Z3 SMT-LIB2 lowering helpers.

use std::collections::BTreeMap;

use leonardo_core::{
    ContentDigest,
    canonical::{CANONICAL_ENCODING_VERSION, CanonicalHasher},
};
use leonardo_verify::z3_adapter::{SmtSpec, SmtVal, SmtVar};
use serde::{Deserialize, Serialize};

use super::{CirAtom, VarName};

/// Proposal status emitted by a candidate translator.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    Ground,
    AbstainContradiction,
    AbstainAmbiguous,
}

/// Complete typed CIR proposal: `precondition(u) => rule_dnf(u)`.
///
/// - `precondition`: conjunction (AND) of atoms; empty means unconditional `true`.
/// - `rule_dnf`: disjunction (OR) of conjunction clauses (AND of atoms); empty means `false`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CirProposal {
    pub status: ProposalStatus,
    pub precondition: Vec<CirAtom>,
    pub rule_dnf: Vec<Vec<CirAtom>>,
}

impl CirProposal {
    pub fn ground(precondition: Vec<CirAtom>, rule_dnf: Vec<Vec<CirAtom>>) -> Self {
        Self {
            status: ProposalStatus::Ground,
            precondition,
            rule_dnf,
        }
    }

    pub fn abstain_contradiction() -> Self {
        Self {
            status: ProposalStatus::AbstainContradiction,
            precondition: Vec::new(),
            rule_dnf: Vec::new(),
        }
    }

    pub fn abstain_ambiguous() -> Self {
        Self {
            status: ProposalStatus::AbstainAmbiguous,
            precondition: Vec::new(),
            rule_dnf: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.precondition.len() > 8 {
            return Err("precondition exceeds max 8 atoms".into());
        }
        if self.rule_dnf.len() > 8 {
            return Err("rule_dnf exceeds max 8 clauses".into());
        }
        for a in &self.precondition {
            a.validate()?;
        }
        for c in &self.rule_dnf {
            if c.len() > 8 {
                return Err("rule_dnf clause exceeds max 8 atoms".into());
            }
            for a in c {
                a.validate()?;
            }
        }
        Ok(())
    }

    pub fn eval_precondition(&self, obs: &BTreeMap<String, SmtVal>) -> bool {
        self.precondition.iter().all(|a| a.eval(obs))
    }

    pub fn eval_rule(&self, obs: &BTreeMap<String, SmtVal>) -> bool {
        if self.rule_dnf.is_empty() {
            return false;
        }
        self.rule_dnf
            .iter()
            .any(|clause| clause.iter().all(|a| a.eval(obs)))
    }

    /// Overall specification semantics: `precondition(u) => rule_dnf(u)`.
    pub fn eval_spec(&self, obs: &BTreeMap<String, SmtVal>) -> bool {
        !self.eval_precondition(obs) || self.eval_rule(obs)
    }

    pub fn precondition_smt2(&self) -> String {
        conj_smt2(&self.precondition)
    }

    pub fn rule_smt2(&self) -> String {
        dnf_smt2(&self.rule_dnf)
    }

    pub fn spec_smt2(&self) -> String {
        let p = self.precondition_smt2();
        let r = self.rule_smt2();
        if self.precondition.is_empty() {
            r
        } else {
            format!("(=> {p} {r})")
        }
    }

    pub fn content_digest(&self) -> ContentDigest {
        let mut h = CanonicalHasher::new("leonardo.cir_proposal", CANONICAL_ENCODING_VERSION);
        let s = serde_json::to_string(self).unwrap_or_default();
        h.update_str(&s);
        h.finish()
    }
}

pub fn conj_smt2(atoms: &[CirAtom]) -> String {
    match atoms.len() {
        0 => "true".to_string(),
        1 => atoms[0].to_smt2(),
        _ => {
            let parts: Vec<String> = atoms.iter().map(CirAtom::to_smt2).collect();
            format!("(and {})", parts.join(" "))
        }
    }
}

pub fn dnf_smt2(clauses: &[Vec<CirAtom>]) -> String {
    match clauses.len() {
        0 => "false".to_string(),
        1 => conj_smt2(&clauses[0]),
        _ => {
            let parts: Vec<String> = clauses.iter().map(|c| conj_smt2(c)).collect();
            format!("(or {})", parts.join(" "))
        }
    }
}

/// Frozen public SMT variables for Z3 verification.
pub fn public_smt_vars() -> Vec<SmtVar> {
    VarName::ALL
        .iter()
        .map(|&v| SmtVar {
            name: v.as_str().to_string(),
            sort: v.smt_sort(),
        })
        .collect()
}

/// Frozen reachable domain `D(u)` in SMT-LIB2.
pub fn domain_smt2() -> String {
    "(and (>= role_level 0) (<= role_level 5) \
     (>= risk_score 0) (<= risk_score 100) \
     (>= load_pct 0) (<= load_pct 100) \
     (>= quota_used 0) (<= quota_used 100))"
        .to_string()
}

/// Independent Rust evaluator for the frozen reachable domain `D(u)`.
pub fn eval_domain(obs: &BTreeMap<String, SmtVal>) -> bool {
    for v in VarName::ALL {
        let Some(val) = obs.get(v.as_str()) else {
            return false;
        };
        let (lo, hi) = v.domain_bounds();
        match (v.is_bool(), val) {
            (true, SmtVal::Bool(_)) => {}
            (false, SmtVal::Int(n)) if *n >= lo && *n <= hi => {}
            _ => return false,
        }
    }
    true
}

/// Build an `SmtSpec` comparing two CIR proposals (`old` vs `new`) on the frozen domain `D(u)`.
pub fn build_diff_smt_spec(old: &CirProposal, new: &CirProposal) -> SmtSpec {
    SmtSpec {
        public_vars: public_smt_vars(),
        aux_decls: String::new(),
        domain_expr: domain_smt2(),
        old_expr: old.spec_smt2(),
        new_expr: new.spec_smt2(),
    }
}

