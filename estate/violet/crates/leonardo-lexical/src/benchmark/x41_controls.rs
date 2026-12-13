//! Fresh Study X-41 `dev` (`12`) and `confirm` (`24`) control strata plus shared X-41 rewrite helpers.

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::{BenchmarkCluster, Rng, Split, Stratum, spec_digest};

pub(super) const BOOLS: [VarName; 4] = [
    VarName::Mfa,
    VarName::Verified,
    VarName::Emergency,
    VarName::Sandboxed,
];

#[derive(Clone)]
pub(super) struct Prop {
    pub atom: CirAtom,
    pub pos: String,
    pub neg: String,
}

impl Prop {
    pub fn from_atom(atom: CirAtom, variant: usize) -> Self {
        let (pos, neg) = (atom_text(atom, variant), atom_text(atom.negate(), variant + 1));
        Self { atom, pos, neg }
    }

    pub fn not(&self) -> CirAtom {
        self.atom.negate()
    }
}

pub(super) fn atom_text(a: CirAtom, variant: usize) -> String {
    let v = a.var.as_str();
    if a.var.is_bool() {
        let b = match a.op {
            CmpOp::Eq => a.val == 1,
            CmpOp::Ne => a.val == 0,
            _ => false,
        };
        return match (b, variant % 3) {
            (true, 0) => format!("{v} is enabled"),
            (true, 1) => format!("{v} is active"),
            (true, _) => format!("{v} is true"),
            (false, 0) => format!("{v} is disabled"),
            (false, 1) => format!("{v} is inactive"),
            (false, _) => format!("{v} is false"),
        };
    }
    match (a.op, variant % 2) {
        (CmpOp::Lt, 0) => format!("{v} is strictly below {}", a.val),
        (CmpOp::Lt, _) => format!("{v} is less than {}", a.val),
        (CmpOp::Le, 0) => format!("{v} is at most {}", a.val),
        (CmpOp::Le, _) => format!("{v} is no more than {}", a.val),
        (CmpOp::Gt, 0) => format!("{v} strictly exceeds {}", a.val),
        (CmpOp::Gt, _) => format!("{v} is strictly above {}", a.val),
        (CmpOp::Ge, 0) => format!("{v} is at least {}", a.val),
        (CmpOp::Ge, _) => format!("{v} reaches {} or higher", a.val),
        (CmpOp::Eq, _) => format!("{v} equals {}", a.val),
        (CmpOp::Ne, _) => format!("{v} does not equal {}", a.val),
    }
}

pub(super) fn rev_text(a: CirAtom) -> String {
    let v = a.var.as_str();
    match a.op {
        CmpOp::Ge => format!("{} does not exceed {v}", a.val),
        CmpOp::Lt => format!("{} strictly exceeds {v}", a.val),
        CmpOp::Le => format!("{} is at least {v}", a.val),
        CmpOp::Gt => format!("{} is strictly below {v}", a.val),
        CmpOp::Eq => format!("{} equals {v}", a.val),
        CmpOp::Ne => format!("{} differs from {v}", a.val),
    }
}

pub(super) struct X41CtrlConfig<'a> {
    pub split: Split,
    pub prefix: &'static str,
    pub domains: &'a [&'a str],
    pub vague_adj: &'a [&'a str],
    pub risk_pairs: &'a [(i64, i64)],
    pub load_pairs: &'a [(i64, i64)],
    pub quota_pairs: &'a [(i64, i64)],
    pub role_bounds: &'a [(i64, i64)],
    pub n_contra: usize,
    pub n_ambig: usize,
}

pub(super) fn push_x41_controls(
    cfg: &X41CtrlConfig<'_>,
    _rng: &mut Rng,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    let verbs = [
        "Permit execution",
        "Allow access",
        "Authorize the transaction",
        "Approve the request",
    ];
    for i in 0..cfg.n_contra {
        let cid = format!("{}-contra-{:02}", cfg.prefix, i + 1);
        let dom = cfg.domains[i % cfg.domains.len()].to_string();
        let (r_lo, r_hi) = cfg.risk_pairs[(i + i / 6) % cfg.risk_pairs.len()];
        let (l_lo, l_hi) = cfg.load_pairs[(i + 1) % cfg.load_pairs.len()];
        let (q_lo, q_hi) = cfg.quota_pairs[(i + 2) % cfg.quota_pairs.len()];
        let (role_lo, role_hi) = cfg.role_bounds[i % cfg.role_bounds.len()];
        let b1 = BOOLS[i % 4];
        let b2 = BOOLS[(i + 1) % 4];
        let verb = verbs[(i + i / 4) % verbs.len()];

        let prose = match i % 6 {
            0 => format!(
                "When risk_score is strictly above {r_hi} and risk_score is at most {r_lo}, {verb} provided {} is true.",
                b1.as_str()
            ),
            1 => format!(
                "{verb} only when {} is active and {} is disabled simultaneously with load_pct below {l_hi}.",
                b1.as_str(),
                b1.as_str()
            ),
            2 => format!(
                "Mandate load_pct strictly above {l_hi} while load_pct is strictly below {l_lo} whenever {} is active.",
                b2.as_str()
            ),
            3 => format!(
                "{verb} if quota_used is at least {q_hi} and quota_used is strictly below {q_lo} when {} holds.",
                b1.as_str()
            ),
            4 => format!(
                "For workloads where role_level is at least {role_hi} and role_level is strictly below {role_lo}, require {} enabled.",
                b2.as_str()
            ),
            _ => format!(
                "{verb} strictly when {} is enabled and risk_score reaches {r_lo} or higher while {} is inactive and risk_score is at most {r_lo}.",
                b1.as_str(),
                b1.as_str()
            ),
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid,
            split: cfg.split,
            stratum: Stratum::ContradictionNegative,
            domain_context: dom,
            source_prose: prose,
            spec_frame_digest: digest,
            gold: CirProposal::abstain_contradiction(),
            ambiguity_pair: None,
        });
    }

    let half_ambig = cfg.n_ambig / 2;
    let vague_adj = cfg.vague_adj;
    for i in 0..cfg.n_ambig {
        let cid = format!("{}-ambig-{:02}", cfg.prefix, i + 1);
        let dom = cfg.domains[(i * 3 + 1) % cfg.domains.len()].to_string();
        let (r_lo, r_hi) = cfg.risk_pairs[(i + i / 2) % cfg.risk_pairs.len()];
        let (l_lo, l_hi) = cfg.load_pairs[(i + i / 3) % cfg.load_pairs.len()];
        let (q_lo, _) = cfg.quota_pairs[(i + 3) % cfg.quota_pairs.len()];
        let (role_lo, _) = cfg.role_bounds[(i + i / 2) % cfg.role_bounds.len()];
        let b1 = BOOLS[(i + 2 + i / 4) % 4];
        let b2 = BOOLS[(i + 3 + i / 3) % 4];
        let verb = verbs[(i + 1 + i / 4) % verbs.len()];

        let (prose, pair) = if i < half_ambig {
            // Unparenthesized 3-atom A or B and C / A and B or C scope ambiguity (no disambiguators).
            if i % 2 == 0 {
                let a = CirAtom::new(VarName::RiskScore, CmpOp::Lt, r_lo);
                let b = CirAtom::new(VarName::LoadPct, CmpOp::Le, l_lo);
                let c = CirAtom::bool_is(b1, true);
                let p = format!(
                    "{verb} if risk_score is strictly below {r_lo} or load_pct is at most {l_lo} and {} is active.",
                    b1.as_str()
                );
                let g1 = CirProposal::ground(vec![], vec![vec![a], vec![b, c]]);
                let g2 = CirProposal::ground(vec![], vec![vec![a, c], vec![b, c]]);
                (p, Some((g1, g2)))
            } else {
                let a = CirAtom::bool_is(b1, true);
                let b = CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q_lo);
                let c = CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role_lo);
                let p = format!(
                    "{verb} when {} is enabled and quota_used is at most {q_lo} or role_level is at least {role_lo}.",
                    b1.as_str()
                );
                let g1 = CirProposal::ground(vec![], vec![vec![a, b], vec![c]]);
                let g2 = CirProposal::ground(vec![], vec![vec![a, b], vec![a, c]]);
                (p, Some((g1, g2)))
            }
        } else {
            // Zero-digit vague thresholds on integer observables.
            let adj = vague_adj[(i - half_ambig) % vague_adj.len()];
            let p = match i % 3 {
                0 => format!(
                    "{verb} only when risk_score remains acceptably {adj} and {} is active.",
                    b1.as_str()
                ),
                1 => format!(
                    "Hold load_pct comfortably {adj} whenever {} is inactive and risk_score looks benign.",
                    b2.as_str()
                ),
                _ => format!(
                    "{verb} only if quota_used stays suitably {adj} while role_level is sufficiently elevated and {} is true.",
                    b1.as_str()
                ),
            };
            let _ = (r_hi, l_hi);
            (p, None)
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid,
            split: cfg.split,
            stratum: Stratum::AmbiguousUnderspecified,
            domain_context: dom,
            source_prose: prose,
            spec_frame_digest: digest,
            gold: CirProposal::abstain_ambiguous(),
            ambiguity_pair: pair,
        });
    }
}
