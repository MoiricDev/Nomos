//! Study X-39 paraphrase-diverse `Split::Train` v2 groundable strata:
//! Boundary (256) + Conditional (256) + EquivalentRewrite (208) = 720 clusters (`train-2000..train-2719`).

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::train_v2_phrases::{
    TrainV2Pools, allow_passive, allow_v, bool_p, cond_open, deny_v, eq_p, ge_p, gt_p, le_p, lt_p,
    ne_p, req_v,
};
use super::{BenchmarkCluster, Rng, Split, Stratum, spec_digest};

const BOOLS: [VarName; 4] = [
    VarName::Mfa,
    VarName::Verified,
    VarName::Emergency,
    VarName::Sandboxed,
];

pub(super) fn push_v2_boundary(
    p: &TrainV2Pools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    for i in 0..256 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let k = i / 16;
        let br = i % 16;
        let s = k * 7 + br * 3;
        let dom = (*rng.pick(p.domains)).to_string();
        let r = p.risk_vals[(k * 5 + br * 7) % p.risk_vals.len()];
        let r_lo = p.risk_vals[(k * 3 + br) % 8];
        let r_hi = p.risk_vals[12 + ((k * 7 + br * 3) % 10)];
        let l = p.load_vals[(k * 5 + br * 3) % p.load_vals.len()];
        let l_lo = p.load_vals[(k * 5 + br) % 6];
        let l_hi = p.load_vals[9 + ((k * 3 + br * 2) % 8)];
        let q = p.quota_vals[(k * 7 + br * 2) % p.quota_vals.len()];
        let role = p.role_vals[(k + br) % p.role_vals.len()];
        let b1 = BOOLS[(k + br) % 4];
        let b2 = BOOLS[(k + br + 1) % 4];
        let b1_val = ((k / 4 + br) % 2) == 0;
        let av = allow_v(s);
        let ap = allow_passive(s);
        let dv = deny_v(s);

        let (prose, gold) = match br {
            0 => (
                format!("{av} when risk_score {} and {}.", lt_p(s, r), bool_p(b1, b1_val, s)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r), CirAtom::bool_is(b1, b1_val)]]),
            ),
            1 => (
                format!("{ap} only if risk_score {} and load_pct {}.", le_p(s, r), le_p(s + 3, l)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r), CirAtom::new(VarName::LoadPct, CmpOp::Le, l)]]),
            ),
            2 => (
                format!("Only requests with role_level {} and quota_used {} are allowed.", gt_p(s, role), lt_p(s + 2, q)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Gt, role), CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
            3 => (
                format!("To proceed, role_level must satisfy role_level {} and load_pct {}.", ge_p(s, role), lt_p(s + 4, l)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role), CirAtom::new(VarName::LoadPct, CmpOp::Lt, l)]]),
            ),
            4 => (
                format!("{av} if either risk_score {} or role_level {}.", le_p(s + 1, r), ge_p(s + 2, role)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r)], vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)]]),
            ),
            5 => (
                format!("{dv} where quota_used {}; allow all remaining cases.", ge_p(s, q)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
            6 => (
                format!("{dv} whenever load_pct {}; otherwise accept.", gt_p(s + 1, l)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Le, l)]]),
            ),
            7 => (
                format!("Block any call with risk_score {}; permit all other calls.", ge_p(s + 2, r)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)]]),
            ),
            8 => (
                format!("{ap} provided {}, {}, and risk_score {}.", bool_p(b1, true, s), bool_p(b2, false, s + 1), le_p(s + 5, r)),
                CirProposal::ground(vec![], vec![vec![CirAtom::bool_is(b1, true), CirAtom::bool_is(b2, false), CirAtom::new(VarName::RiskScore, CmpOp::Le, r)]]),
            ),
            9 => (
                format!("{av} whenever either quota_used {} or {}.", lt_p(s + 2, q), bool_p(b1, true, s + 3)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)], vec![CirAtom::bool_is(b1, true)]]),
            ),
            10 => (
                format!("Risk_score {} and load_pct {} are both required for admission.", ge_p(s, r_lo), le_p(s + 1, l_hi)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Ge, r_lo), CirAtom::new(VarName::LoadPct, CmpOp::Le, l_hi)]]),
            ),
            11 => (
                format!("{av} if risk_score is between {r_lo} and {r_hi} inclusive (risk_score >= {r_lo} and risk_score <= {r_hi})."),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Ge, r_lo), CirAtom::new(VarName::RiskScore, CmpOp::Le, r_hi)]]),
            ),
            12 => (
                format!("{ap} when load_pct {} and load_pct {}.", gt_p(s, l_lo), lt_p(s + 3, l_hi)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Gt, l_lo), CirAtom::new(VarName::LoadPct, CmpOp::Lt, l_hi)]]),
            ),
            13 => (
                format!("{av} solely when role_level {} and quota_used {}.", eq_p(s, role), le_p(s + 2, q)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Eq, role), CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q)]]),
            ),
            14 => (
                format!("{ap} provided role_level {} and {}.", ne_p(s, role), bool_p(b1, b1_val, s + 2)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ne, role), CirAtom::bool_is(b1, b1_val)]]),
            ),
            _ => (
                format!("{av} if either (risk_score {} and {}) or {}.", lt_p(s, r), bool_p(b1, true, s), bool_p(b2, true, s + 4)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r), CirAtom::bool_is(b1, true)], vec![CirAtom::bool_is(b2, true)]]),
            ),
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::BoundaryStrictInclusive,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest, gold, ambiguity_pair: None,
        });
    }
}

pub(super) fn push_v2_conditional(
    p: &TrainV2Pools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    for i in 0..256 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let k = i / 16;
        let br = i % 16;
        let s = k * 7 + br * 3;
        let dom = (*rng.pick(p.domains)).to_string();
        let r = p.risk_vals[(k * 5 + br * 3 + 1) % p.risk_vals.len()];
        let l = p.load_vals[(k * 5 + br * 2 + 1) % p.load_vals.len()];
        let q = p.quota_vals[(k * 7 + br * 3 + 1) % p.quota_vals.len()];
        let role = p.role_vals[(k + br) % p.role_vals.len()];
        let op = cond_open(s);
        let rq = req_v(s);
        let b1 = BOOLS[(k + br) % 4];
        let b2 = BOOLS[(k + br + 2) % 4];

        let (prose, gold) = match br {
            0 => (
                format!("{op} {} and {}, {rq} {} and risk_score {}.", bool_p(VarName::Verified, true, s), bool_p(VarName::Emergency, false, s + 1), bool_p(VarName::Mfa, true, s + 2), lt_p(s, r)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Verified, true), CirAtom::bool_is(VarName::Emergency, false)], vec![vec![CirAtom::bool_is(VarName::Mfa, true), CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)]]),
            ),
            1 => (
                format!("{op} {}, {rq} load_pct {} and quota_used {}.", bool_p(VarName::Sandboxed, false, s), le_p(s, l), lt_p(s + 1, q)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Sandboxed, false)], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Le, l), CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
            2 => (
                format!("{op} role_level {}, {rq} either {} or risk_score {}.", ge_p(s, role), bool_p(VarName::Mfa, true, s), le_p(s + 2, r)),
                CirProposal::ground(vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)], vec![vec![CirAtom::bool_is(VarName::Mfa, true)], vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r)]]),
            ),
            3 => (
                format!("{op} {} and load_pct {}, {rq} role_level {} and {}.", bool_p(VarName::Emergency, false, s), gt_p(s, l), ge_p(s + 1, role), bool_p(VarName::Mfa, true, s + 3)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Emergency, false), CirAtom::new(VarName::LoadPct, CmpOp::Gt, l)], vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role), CirAtom::bool_is(VarName::Mfa, true)]]),
            ),
            4 => (
                format!("If {}, then risk_score must satisfy risk_score {} and quota_used {}.", bool_p(VarName::Mfa, false, s), le_p(s + 1, r), le_p(s + 3, q)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Mfa, false)], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r), CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q)]]),
            ),
            5 => (
                format!("{op} {}, {rq} {} and role_level {}.", bool_p(VarName::Verified, false, s), bool_p(VarName::Sandboxed, true, s + 1), lt_p(s + 2, role)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Verified, false)], vec![vec![CirAtom::bool_is(VarName::Sandboxed, true), CirAtom::new(VarName::RoleLevel, CmpOp::Lt, role)]]),
            ),
            6 => (
                format!("{op} quota_used {} and {}, {rq} {} and load_pct {}.", ge_p(s, q), bool_p(VarName::Emergency, false, s + 2), bool_p(VarName::Verified, true, s + 1), lt_p(s + 3, l)),
                CirProposal::ground(vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Ge, q), CirAtom::bool_is(VarName::Emergency, false)], vec![vec![CirAtom::bool_is(VarName::Verified, true), CirAtom::new(VarName::LoadPct, CmpOp::Lt, l)]]),
            ),
            7 => (
                format!("{op} {} and risk_score {}, {rq} both {} and role_level {}.", bool_p(VarName::Sandboxed, false, s + 1), gt_p(s + 2, r), bool_p(VarName::Mfa, true, s), ge_p(s + 3, role)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Sandboxed, false), CirAtom::new(VarName::RiskScore, CmpOp::Gt, r)], vec![vec![CirAtom::bool_is(VarName::Mfa, true), CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)]]),
            ),
            // Obligation-first / inverted conditionals (8..13):
            8 => (
                format!("Require {} and risk_score {}, whenever {}.", bool_p(VarName::Mfa, true, s), le_p(s + 1, r), bool_p(VarName::Verified, false, s + 2)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Verified, false)], vec![vec![CirAtom::bool_is(VarName::Mfa, true), CirAtom::new(VarName::RiskScore, CmpOp::Le, r)]]),
            ),
            9 => (
                format!("Load_pct {} and {} are mandatory, for requests where role_level {}.", lt_p(s, l), bool_p(VarName::Sandboxed, true, s + 1), lt_p(s + 2, role)),
                CirProposal::ground(vec![CirAtom::new(VarName::RoleLevel, CmpOp::Lt, role)], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Lt, l), CirAtom::bool_is(VarName::Sandboxed, true)]]),
            ),
            10 => (
                format!("Enforce quota_used {} and {}, if {} and risk_score {}.", le_p(s + 2, q), bool_p(VarName::Verified, true, s), bool_p(VarName::Emergency, false, s + 3), ge_p(s + 1, r)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Emergency, false), CirAtom::new(VarName::RiskScore, CmpOp::Ge, r)], vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q), CirAtom::bool_is(VarName::Verified, true)]]),
            ),
            11 => (
                format!("Either {} or role_level {} must hold, whenever load_pct {}.", bool_p(VarName::Mfa, true, s + 2), ge_p(s, role), ge_p(s + 4, l)),
                CirProposal::ground(vec![CirAtom::new(VarName::LoadPct, CmpOp::Ge, l)], vec![vec![CirAtom::bool_is(VarName::Mfa, true)], vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)]]),
            ),
            12 => (
                format!("{op} {}, deny any request where risk_score {}; permit others under this guard.", bool_p(b1, true, s), ge_p(s + 2, r)),
                CirProposal::ground(vec![CirAtom::bool_is(b1, true)], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)]]),
            ),
            13 => (
                format!("{op} quota_used {}, block calls where load_pct {} (otherwise allow).", gt_p(s, q), gt_p(s + 3, l)),
                CirProposal::ground(vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Gt, q)], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Le, l)]]),
            ),
            14 => (
                format!("{op} {}, {rq} either ({} and risk_score {}) or role_level {}.", bool_p(VarName::Emergency, false, s), bool_p(VarName::Mfa, true, s + 1), le_p(s + 2, r), ge_p(s + 3, role)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Emergency, false)], vec![vec![CirAtom::bool_is(VarName::Mfa, true), CirAtom::new(VarName::RiskScore, CmpOp::Le, r)], vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)]]),
            ),
            _ => (
                format!("Mandate {} and quota_used {}, in all cases where {} and role_level {}.", bool_p(b2, true, s + 1), lt_p(s + 4, q), bool_p(b1, false, s), le_p(s + 2, role)),
                CirProposal::ground(vec![CirAtom::bool_is(b1, false), CirAtom::new(VarName::RoleLevel, CmpOp::Le, role)], vec![vec![CirAtom::bool_is(b2, true), CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::ConditionalPrecondition,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest, gold, ambiguity_pair: None,
        });
    }
}

pub(super) fn push_v2_rewrite(
    p: &TrainV2Pools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    for i in 0..208 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let k = i / 13;
        let br = i % 13;
        let s = k * 7 + br * 3;
        let dom = (*rng.pick(p.domains)).to_string();
        let r = p.risk_vals[(k * 5 + br * 7 + 2) % p.risk_vals.len()];
        let l = p.load_vals[(k * 5 + br * 3 + 2) % p.load_vals.len()];
        let q = p.quota_vals[(k * 7 + br * 2 + 2) % p.quota_vals.len()];
        let role = p.role_vals[(k + br) % p.role_vals.len()];
        let b1 = BOOLS[(k + br) % 4];
        let b2 = BOOLS[(k + br + 1) % 4];

        let (prose, gold) = match br {
            0 => (
                format!("Never block a request unless either risk_score {} or load_pct {}.", gt_p(s, r), ge_p(s + 1, l)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r), CirAtom::new(VarName::LoadPct, CmpOp::Lt, l)]]),
            ),
            1 => (
                format!("Refuse the caller only when neither {} nor role_level {}; allow otherwise.", bool_p(VarName::Mfa, true, s), ge_p(s + 2, role)),
                CirProposal::ground(vec![], vec![vec![CirAtom::bool_is(VarName::Mfa, true)], vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)]]),
            ),
            2 => (
                format!("Unless {}, reject every workload with quota_used {}; permit all others.", bool_p(VarName::Emergency, true, s), ge_p(s + 2, q)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Emergency, false)], vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
            3 => (
                format!("No caller with {} may proceed unless risk_score {}; all other callers are unconstrained.", bool_p(VarName::Verified, true, s), lt_p(s + 1, r)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Verified, true)], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)]]),
            ),
            4 => (
                format!("Disallow the state where load_pct {} while {}; allow all other states.", gt_p(s + 2, l), bool_p(VarName::Sandboxed, false, s)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Le, l)], vec![CirAtom::bool_is(VarName::Sandboxed, true)]]),
            ),
            5 => (
                format!("Permit the call whenever {r} is at least risk_score and {role} does not exceed role_level (cap quota_used {}).", le_p(s, q)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r), CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role), CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q)]]),
            ),
            6 => (
                format!("Reject if either quota_used {} or {}; allow all remaining requests.", gt_p(s, q), bool_p(b1, false, s + 1)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q), CirAtom::bool_is(b1, true)]]),
            ),
            7 => (
                format!("Forbid any combination of risk_score {} and load_pct {}; permit all other combinations.", ge_p(s, r), ge_p(s + 3, l)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)], vec![CirAtom::new(VarName::LoadPct, CmpOp::Lt, l)]]),
            ),
            8 => (
                format!("Only when risk_score {} may a request with {} be admitted; requests without {} are unconstrained.", le_p(s + 1, r), bool_p(b1, true, s), bool_p(b1, true, s)),
                CirProposal::ground(vec![CirAtom::bool_is(b1, true)], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r)]]),
            ),
            9 => (
                format!("Allow if {} and either risk_score {} or role_level {}.", bool_p(b1, true, s), lt_p(s + 2, r), ge_p(s + 1, role)),
                CirProposal::ground(vec![], vec![vec![CirAtom::bool_is(b1, true), CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)], vec![CirAtom::bool_is(b1, true), CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)]]),
            ),
            10 => (
                format!("Do not deny a transaction except when both quota_used {} and {}.", ge_p(s + 1, q), bool_p(b2, false, s + 2)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)], vec![CirAtom::bool_is(b2, true)]]),
            ),
            11 => (
                format!("Authorize execution when {l} strictly exceeds load_pct and {q} is greater than quota_used."),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Lt, l), CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
            _ => {
                let v1 = (k / 4) % 2 == 0;
                let v2 = (k / 8) % 2 == 0;
                (
                    format!("Whenever {} and role_level {}, {} must not occur (reject if both hold); otherwise permit.", bool_p(b1, v1, k), ge_p(k + 1, role), bool_p(b2, v2, k + 3)),
                    CirProposal::ground(vec![CirAtom::bool_is(b1, v1), CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)], vec![vec![CirAtom::bool_is(b2, !v2)]]),
                )
            }
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::EquivalentRewrite,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest, gold, ambiguity_pair: None,
        });
    }
}
