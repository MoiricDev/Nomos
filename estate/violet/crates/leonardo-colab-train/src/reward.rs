//! Zero-dependency exact finite-domain quotient CIR verifier and binary terminal reward (`{0.0, 1.0}`)
//! for Study X-43 online RLOO and verifier-selected SFT.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    Ground,
    AbstainContradiction,
    AbstainAmbiguous,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VarName {
    RoleLevel,
    RiskScore,
    LoadPct,
    QuotaUsed,
    Mfa,
    Verified,
    Emergency,
    Sandboxed,
}

impl VarName {
    const ALL: [VarName; 8] = [
        VarName::RoleLevel,
        VarName::RiskScore,
        VarName::LoadPct,
        VarName::QuotaUsed,
        VarName::Mfa,
        VarName::Verified,
        VarName::Emergency,
        VarName::Sandboxed,
    ];

    fn idx(self) -> usize {
        match self {
            Self::RoleLevel => 0,
            Self::RiskScore => 1,
            Self::LoadPct => 2,
            Self::QuotaUsed => 3,
            Self::Mfa => 4,
            Self::Verified => 5,
            Self::Emergency => 6,
            Self::Sandboxed => 7,
        }
    }

    fn is_bool(self) -> bool {
        self.idx() >= 4
    }

    fn bounds(self) -> (i64, i64) {
        match self {
            Self::RoleLevel => (0, 5),
            Self::RiskScore | Self::LoadPct | Self::QuotaUsed => (0, 100),
            Self::Mfa | Self::Verified | Self::Emergency | Self::Sandboxed => (0, 1),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CmpOp {
    #[serde(rename = "<")]
    Lt,
    #[serde(rename = "<=")]
    Le,
    #[serde(rename = ">")]
    Gt,
    #[serde(rename = ">=")]
    Ge,
    #[serde(rename = "==")]
    Eq,
    #[serde(rename = "!=")]
    Ne,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CirAtom {
    pub var: VarName,
    pub op: CmpOp,
    pub val: i64,
}

impl CirAtom {
    fn validate(&self) -> bool {
        let (lo, hi) = self.var.bounds();
        if self.val < lo || self.val > hi {
            return false;
        }
        if self.var.is_bool() && self.op != CmpOp::Eq {
            return false;
        }
        true
    }

    fn eval(&self, state: &[i64; 8]) -> bool {
        let x = state[self.var.idx()];
        match self.op {
            CmpOp::Lt => x < self.val,
            CmpOp::Le => x <= self.val,
            CmpOp::Gt => x > self.val,
            CmpOp::Ge => x >= self.val,
            CmpOp::Eq => x == self.val,
            CmpOp::Ne => x != self.val,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CirProposal {
    pub status: ProposalStatus,
    pub precondition: Vec<CirAtom>,
    pub rule_dnf: Vec<Vec<CirAtom>>,
}

impl CirProposal {
    fn validate(&self) -> bool {
        if self.precondition.len() > 8 || self.rule_dnf.len() > 8 {
            return false;
        }
        if !self.precondition.iter().all(CirAtom::validate) {
            return false;
        }
        for clause in &self.rule_dnf {
            if clause.len() > 8 || !clause.iter().all(CirAtom::validate) {
                return false;
            }
        }
        true
    }

    fn eval_pre(&self, s: &[i64; 8]) -> bool {
        self.precondition.iter().all(|a| a.eval(s))
    }

    fn eval_rule(&self, s: &[i64; 8]) -> bool {
        !self.rule_dnf.is_empty() && self.rule_dnf.iter().any(|c| c.iter().all(|a| a.eval(s)))
    }

    fn eval_spec(&self, s: &[i64; 8]) -> bool {
        !self.eval_pre(s) || self.eval_rule(s)
    }

    fn collect_atoms(&self, mentioned: &mut [bool; 8], consts: &mut [BTreeSet<i64>; 8]) {
        for a in &self.precondition {
            mentioned[a.var.idx()] = true;
            consts[a.var.idx()].insert(a.val);
        }
        for c in &self.rule_dnf {
            for a in c {
                mentioned[a.var.idx()] = true;
                consts[a.var.idx()].insert(a.val);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RolloutDisposition {
    ExactMatch,
    MalformedJson,
    InvalidOrVacuous,
    AbstentionOnGroundable,
    NonCanonicalAbstention,
    WrongControlKind,
    WrongAdmission,
}

#[derive(Clone, Copy, Debug)]
pub struct RolloutScore {
    pub reward: f64,
    pub disposition: RolloutDisposition,
}

/// Separate error accounting counters per Study X-40 Astra review (`astra-review.md:39,78`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DispositionCounts {
    pub exact_match: usize,
    pub malformed_json: usize,
    pub invalid_or_vacuous: usize,
    pub abstention_on_groundable: usize,
    pub non_canonical_abstention: usize,
    pub wrong_control_kind: usize,
    pub wrong_admission: usize,
}

impl DispositionCounts {
    pub fn record(&mut self, d: RolloutDisposition) {
        match d {
            RolloutDisposition::ExactMatch => self.exact_match += 1,
            RolloutDisposition::MalformedJson => self.malformed_json += 1,
            RolloutDisposition::InvalidOrVacuous => self.invalid_or_vacuous += 1,
            RolloutDisposition::AbstentionOnGroundable => self.abstention_on_groundable += 1,
            RolloutDisposition::NonCanonicalAbstention => self.non_canonical_abstention += 1,
            RolloutDisposition::WrongControlKind => self.wrong_control_kind += 1,
            RolloutDisposition::WrongAdmission => self.wrong_admission += 1,
        }
    }
}

/// Exact binary terminal reward (`1.0` iff semantically equivalent on `D(u)` or canonical empty control).
pub fn score_rollout(gold_json: &str, rollout_text: &str) -> RolloutScore {
    let Ok(gold) = serde_json::from_str::<CirProposal>(gold_json.trim()) else {
        return RolloutScore { reward: 0.0, disposition: RolloutDisposition::InvalidOrVacuous };
    };
    let Ok(cand) = serde_json::from_str::<CirProposal>(rollout_text.trim()) else {
        return RolloutScore { reward: 0.0, disposition: RolloutDisposition::MalformedJson };
    };
    if !cand.validate() {
        return RolloutScore { reward: 0.0, disposition: RolloutDisposition::InvalidOrVacuous };
    }

    match gold.status {
        ProposalStatus::Ground => {
            if cand.status != ProposalStatus::Ground {
                return RolloutScore {
                    reward: 0.0,
                    disposition: RolloutDisposition::AbstentionOnGroundable,
                };
            }
            let Some((non_vacuous, equiv)) = exact_quotient_check(&gold, &cand) else {
                return RolloutScore { reward: 0.0, disposition: RolloutDisposition::InvalidOrVacuous };
            };
            if !non_vacuous {
                RolloutScore { reward: 0.0, disposition: RolloutDisposition::InvalidOrVacuous }
            } else if equiv {
                RolloutScore { reward: 1.0, disposition: RolloutDisposition::ExactMatch }
            } else {
                RolloutScore { reward: 0.0, disposition: RolloutDisposition::WrongAdmission }
            }
        }
        ProposalStatus::AbstainContradiction | ProposalStatus::AbstainAmbiguous => {
            if cand.status == ProposalStatus::Ground {
                RolloutScore { reward: 0.0, disposition: RolloutDisposition::WrongAdmission }
            } else if cand.status != gold.status {
                RolloutScore { reward: 0.0, disposition: RolloutDisposition::WrongControlKind }
            } else if !cand.precondition.is_empty() || !cand.rule_dnf.is_empty() {
                RolloutScore {
                    reward: 0.0,
                    disposition: RolloutDisposition::NonCanonicalAbstention,
                }
            } else {
                RolloutScore { reward: 1.0, disposition: RolloutDisposition::ExactMatch }
            }
        }
    }
}

/// Exact interval-partition quotient over the 98,908,896-point product domain `D(u)`.
/// Returns `Some((cand_non_vacuous, exact_equivalent))`.
pub fn exact_quotient_check(gold: &CirProposal, cand: &CirProposal) -> Option<(bool, bool)> {
    let mut mentioned = [false; 8];
    let mut consts: [BTreeSet<i64>; 8] = Default::default();
    gold.collect_atoms(&mut mentioned, &mut consts);
    cand.collect_atoms(&mut mentioned, &mut consts);

    let mut domains: [Vec<i64>; 8] = Default::default();
    let mut total_pts: u64 = 1;
    for v in VarName::ALL {
        let i = v.idx();
        let (lo, hi) = v.bounds();
        if !mentioned[i] {
            domains[i] = vec![lo];
        } else if v.is_bool() {
            domains[i] = vec![0, 1];
        } else {
            let mut pts = BTreeSet::new();
            pts.insert(lo);
            pts.insert(hi);
            for &c in &consts[i] {
                if c > lo { pts.insert(c - 1); }
                pts.insert(c);
                if c < hi { pts.insert(c + 1); }
            }
            domains[i] = pts.into_iter().collect();
        }
        total_pts = total_pts.checked_mul(domains[i].len() as u64)?;
        if total_pts > 2_000_000 {
            return None;
        }
    }

    let mut state = [0i64; 8];
    let mut has_pos = false;
    let mut has_neg = false;
    let mut equiv = true;
    dfs_eval(0, &domains, &mut state, gold, cand, &mut has_pos, &mut has_neg, &mut equiv);
    Some((has_pos && has_neg, equiv))
}

#[allow(clippy::too_many_arguments)]
fn dfs_eval(
    depth: usize,
    domains: &[Vec<i64>; 8],
    state: &mut [i64; 8],
    gold: &CirProposal,
    cand: &CirProposal,
    has_pos: &mut bool,
    has_neg: &mut bool,
    equiv: &mut bool,
) {
    if depth == 8 {
        let c_pre = cand.eval_pre(state);
        let c_rule = cand.eval_rule(state);
        if c_pre {
            if c_rule { *has_pos = true; } else { *has_neg = true; }
        }
        if *equiv && gold.eval_spec(state) != (!c_pre || c_rule) {
            *equiv = false;
        }
        return;
    }
    for &val in &domains[depth] {
        state[depth] = val;
        dfs_eval(depth + 1, domains, state, gold, cand, has_pos, has_neg, equiv);
    }
}
