//! Strictly disjoint `Split::Train` groundable strata (Strata 1–3: 128 + 128 + 96 = 352 clusters).
//! Fresh cluster IDs `train-1000..train-1351`, fresh domains, fresh thresholds, diverse phrasings.

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::{BenchmarkCluster, Rng, Split, Stratum, spec_digest};

pub(super) struct TrainPools<'a> {
    pub domains: &'a [&'a str],
    pub risk_vals: &'a [i64],
    pub load_vals: &'a [i64],
    pub quota_vals: &'a [i64],
    pub role_vals: &'a [i64],
}

fn lt_phrase(i: usize, v: i64) -> String {
    match i % 5 {
        0 => format!("strictly below {v}"),
        1 => format!("strictly under {v}"),
        2 => format!("less than {v}"),
        3 => format!("remains below {v}"),
        _ => format!("stays under {v}"),
    }
}

fn le_phrase(i: usize, v: i64) -> String {
    match i % 5 {
        0 => format!("at most {v}"),
        1 => format!("no more than {v}"),
        2 => format!("does not exceed {v}"),
        3 => format!("capped at {v} inclusive"),
        _ => format!("no greater than {v}"),
    }
}

fn gt_phrase(i: usize, v: i64) -> String {
    match i % 5 {
        0 => format!("strictly exceeds {v}"),
        1 => format!("strictly above {v}"),
        2 => format!("greater than {v}"),
        3 => format!("exceeds {v}"),
        _ => format!("goes above {v}"),
    }
}

fn ge_phrase(i: usize, v: i64) -> String {
    match i % 5 {
        0 => format!("at least {v}"),
        1 => format!("{v} or higher"),
        2 => format!("{v} or above"),
        3 => format!("reaches at least {v}"),
        _ => format!("reaches {v} or more"),
    }
}

fn bool_phrase(var: VarName, val: bool, style: usize) -> String {
    let name = var.as_str();
    match (val, style % 4) {
        (true, 0) => format!("{name} is true"),
        (true, 1) => format!("{name} is enabled"),
        (true, 2) => format!("{name} is active"),
        (true, _) => format!("{name} holds"),
        (false, 0) => format!("{name} is false"),
        (false, 1) => format!("{name} is disabled"),
        (false, 2) => format!("{name} is off"),
        (false, _) => format!("{name} is inactive"),
    }
}

fn allow_verb(i: usize) -> &'static str {
    const VERBS: &[&str] = &[
        "Allow the request",
        "Permit the operation",
        "Grant execution",
        "Authorize the workload",
        "Approve the call",
        "Accept the transaction",
        "Admit the job",
        "Clear the action",
    ];
    VERBS[i % VERBS.len()]
}

fn deny_verb(i: usize) -> &'static str {
    const VERBS: &[&str] = &[
        "Reject any request",
        "Block every action",
        "Deny any traffic",
        "Refuse execution",
    ];
    VERBS[i % VERBS.len()]
}

pub(super) fn push_train_boundary(
    p: &TrainPools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    let bools = [VarName::Mfa, VarName::Verified, VarName::Emergency, VarName::Sandboxed];
    for i in 0..128 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let k = i / 10;
        let br = i % 10;
        let dom = (*rng.pick(p.domains)).to_string();
        let r = p.risk_vals[(k + br * 3) % p.risk_vals.len()];
        let l = p.load_vals[(k + br * 5) % p.load_vals.len()];
        let q = p.quota_vals[(k + br * 7) % p.quota_vals.len()];
        let role = p.role_vals[k % p.role_vals.len()];
        let b1 = bools[k % 4];
        let b2 = bools[(k + 1) % 4];
        let b1_val = (k / 4).is_multiple_of(2);
        let av = allow_verb(k + br);
        let dv = deny_verb(k + br);

        let (prose, gold) = match i % 10 {
            0 => (
                format!("{av} when risk_score is {} and {}.", lt_phrase(i, r), bool_phrase(b1, b1_val, i)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r), CirAtom::bool_is(b1, b1_val)]]),
            ),
            1 => (
                format!("{av} provided risk_score is {} and load_pct {}.", le_phrase(i, r), le_phrase(i + 2, l)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r), CirAtom::new(VarName::LoadPct, CmpOp::Le, l)]]),
            ),
            2 => (
                format!("{av} if role_level {} and quota_used is {}.", gt_phrase(i, role), lt_phrase(i + 1, q)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Gt, role), CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
            3 => (
                format!("{av} whenever role_level is {} and load_pct {}.", ge_phrase(i, role), lt_phrase(i + 3, l)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role), CirAtom::new(VarName::LoadPct, CmpOp::Lt, l)]]),
            ),
            4 => (
                format!("{av} if either risk_score is {} or role_level is {}.", le_phrase(i + 1, r), ge_phrase(i + 2, role)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r)], vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)]]),
            ),
            5 => (
                format!("{dv} where quota_used is {}; allow all remaining cases.", ge_phrase(i, q)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
            6 => (
                format!("{dv} whenever load_pct {}; otherwise accept.", gt_phrase(i + 1, l)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Le, l)]]),
            ),
            7 => (
                format!("{dv} if risk_score is {}; permit all other requests.", ge_phrase(i + 2, r)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)]]),
            ),
            8 => (
                format!("{av} when {}, {}, and risk_score is {}.", bool_phrase(b1, true, i), bool_phrase(b2, false, i + 1), le_phrase(i + 3, r)),
                CirProposal::ground(vec![], vec![vec![CirAtom::bool_is(b1, true), CirAtom::bool_is(b2, false), CirAtom::new(VarName::RiskScore, CmpOp::Le, r)]]),
            ),
            _ => (
                format!("{av} whenever either quota_used is {} or {}.", lt_phrase(i + 2, q), bool_phrase(b1, true, i + 2)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)], vec![CirAtom::bool_is(b1, true)]]),
            ),
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::BoundaryStrictInclusive,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest, gold, ambiguity_pair: None,
        });
    }
}

pub(super) fn push_train_conditional(
    p: &TrainPools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    let openers = ["For requests where", "Whenever", "Given that", "Under the precondition that", "When", "Provided", "Assuming", "In cases where"];
    let reqs = ["require", "enforce", "demand that", "satisfy"];
    for i in 0..128 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let k = i / 8;
        let br = i % 8;
        let dom = (*rng.pick(p.domains)).to_string();
        let r = p.risk_vals[(k + br * 3 + 1) % p.risk_vals.len()];
        let l = p.load_vals[(k + br * 5 + 1) % p.load_vals.len()];
        let q = p.quota_vals[(k + br * 7 + 1) % p.quota_vals.len()];
        let role = p.role_vals[k % p.role_vals.len()];
        let op = openers[k % openers.len()];
        let rq = reqs[(k / 4) % reqs.len()];

        let (prose, gold) = match i % 8 {
            0 => (
                format!("{op} {} and {}, {rq} {} and risk_score is {}.", bool_phrase(VarName::Verified, true, i), bool_phrase(VarName::Emergency, false, i + 1), bool_phrase(VarName::Mfa, true, i + 2), lt_phrase(i, r)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Verified, true), CirAtom::bool_is(VarName::Emergency, false)], vec![vec![CirAtom::bool_is(VarName::Mfa, true), CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)]]),
            ),
            1 => (
                format!("{op} {}, {rq} load_pct is {} and quota_used {}.", bool_phrase(VarName::Sandboxed, false, i), le_phrase(i, l), lt_phrase(i + 1, q)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Sandboxed, false)], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Le, l), CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
            2 => (
                format!("{op} role_level is {}, {rq} either {} or risk_score is {}.", ge_phrase(i, role), bool_phrase(VarName::Mfa, true, i), le_phrase(i + 2, r)),
                CirProposal::ground(vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)], vec![vec![CirAtom::bool_is(VarName::Mfa, true)], vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r)]]),
            ),
            3 => (
                format!("{op} {} and load_pct {}, {rq} role_level is {} and {}.", bool_phrase(VarName::Emergency, false, i), gt_phrase(i, l), ge_phrase(i + 1, role), bool_phrase(VarName::Mfa, true, i + 3)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Emergency, false), CirAtom::new(VarName::LoadPct, CmpOp::Gt, l)], vec![vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role), CirAtom::bool_is(VarName::Mfa, true)]]),
            ),
            4 => (
                format!("If {}, then risk_score must be {} and quota_used must be {}.", bool_phrase(VarName::Mfa, false, i), le_phrase(i + 1, r), le_phrase(i + 3, q)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Mfa, false)], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r), CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q)]]),
            ),
            5 => (
                format!("{op} {}, {rq} {} and role_level is {}.", bool_phrase(VarName::Verified, false, i), bool_phrase(VarName::Sandboxed, true, i + 1), lt_phrase(i + 2, role)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Verified, false)], vec![vec![CirAtom::bool_is(VarName::Sandboxed, true), CirAtom::new(VarName::RoleLevel, CmpOp::Lt, role)]]),
            ),
            6 => (
                format!("{op} quota_used is {} and {}, {rq} {} and load_pct {}.", ge_phrase(i, q), bool_phrase(VarName::Emergency, false, i + 2), bool_phrase(VarName::Verified, true, i + 1), lt_phrase(i + 3, l)),
                CirProposal::ground(vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Ge, q), CirAtom::bool_is(VarName::Emergency, false)], vec![vec![CirAtom::bool_is(VarName::Verified, true), CirAtom::new(VarName::LoadPct, CmpOp::Lt, l)]]),
            ),
            _ => (
                format!("{op} {} and risk_score {}, {rq} both {} and role_level is {}.", bool_phrase(VarName::Sandboxed, false, i + 1), gt_phrase(i + 2, r), bool_phrase(VarName::Mfa, true, i), ge_phrase(i + 3, role)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Sandboxed, false), CirAtom::new(VarName::RiskScore, CmpOp::Gt, r)], vec![vec![CirAtom::bool_is(VarName::Mfa, true), CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)]]),
            ),
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::ConditionalPrecondition,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest, gold, ambiguity_pair: None,
        });
    }
}

pub(super) fn push_train_rewrite(
    p: &TrainPools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    for i in 0..96 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let k = i / 6;
        let br = i % 6;
        let dom = (*rng.pick(p.domains)).to_string();
        let r = p.risk_vals[(k + br * 3 + 2) % p.risk_vals.len()];
        let l = p.load_vals[(k + br * 5 + 2) % p.load_vals.len()];
        let q = p.quota_vals[(k + br * 7 + 2) % p.quota_vals.len()];
        let role = p.role_vals[k % p.role_vals.len()];

        let (prose, gold) = match i % 6 {
            0 => (
                format!("Never block a request unless either risk_score {} or load_pct is {}.", gt_phrase(k, r), ge_phrase(k + 1, l)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r), CirAtom::new(VarName::LoadPct, CmpOp::Lt, l)]]),
            ),
            1 => (
                format!("Refuse the caller only when neither {} nor role_level is {}; allow otherwise.", bool_phrase(VarName::Mfa, true, k / 4), ge_phrase(k, role)),
                CirProposal::ground(vec![], vec![vec![CirAtom::bool_is(VarName::Mfa, true)], vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)]]),
            ),
            2 => (
                format!("Unless {}, reject every workload with quota_used {}; permit all others.", bool_phrase(VarName::Emergency, true, k / 4), ge_phrase(k + 2, q)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Emergency, false)], vec![vec![CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q)]]),
            ),
            3 => (
                format!("No caller with {} may proceed unless risk_score {}; all other callers are unconstrained.", bool_phrase(VarName::Verified, true, k / 4), lt_phrase(k + 1, r)),
                CirProposal::ground(vec![CirAtom::bool_is(VarName::Verified, true)], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Lt, r)]]),
            ),
            4 => (
                format!("Disallow the state where load_pct {} while {}; allow all other states.", gt_phrase(k + 2, l), bool_phrase(VarName::Sandboxed, false, k / 4)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::LoadPct, CmpOp::Le, l)], vec![CirAtom::bool_is(VarName::Sandboxed, true)]]),
            ),
            _ => (
                format!("Permit the call whenever {r} is at least risk_score and {role} does not exceed role_level (cap quota_used {}).", le_phrase(k, q)),
                CirProposal::ground(vec![], vec![vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r), CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role), CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q)]]),
            ),
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::EquivalentRewrite,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest, gold, ambiguity_pair: None,
        });
    }
}
