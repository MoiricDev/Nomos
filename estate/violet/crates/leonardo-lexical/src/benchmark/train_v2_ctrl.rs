//! Study X-39 `Split::Train` v2 control strata (152 contradiction + 152 ambiguous = 304 clusters)
//! and top-level `generate_train_v2()` assembly (`N = 1,024`, IDs `train-2000..train-3023`).

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::train_v2::{push_v2_boundary, push_v2_conditional, push_v2_rewrite};
use super::train_v2_phrases::TrainV2Pools;
use super::{BenchmarkCluster, Rng, Split, Stratum, spec_digest};

pub fn generate_train_v2() -> Vec<BenchmarkCluster> {
    let mut rng = Rng::new(0x5839_77A2_0004_F17E);
    let domains: &[&str] = &[
        "Edge Compute Policy",
        "Billing Guard Policy",
        "Database Replica Gate",
        "Service Mesh Rule",
        "Batch Pipeline Policy",
        "Audit Vault Control",
        "Deployment Rollout Gate",
        "Queue Admission Rule",
        "Cache Eviction Guard",
        "Ingress Proxy Policy",
        "Metrics Export Gate",
        "Webhook Dispatch Rule",
        "Tenant Isolation Policy",
        "Artifact Registry Gate",
        "Job Scheduler Rule",
        "Secret Rotation Policy",
    ];
    // Strictly disjoint from dev and confirm threshold pools.
    let risk_vals: &[i64] = &[
        11, 13, 17, 19, 22, 25, 28, 31, 34, 37, 40, 43, 46, 49, 53, 56, 60, 64, 68, 73, 77, 81, 85,
        89,
    ];
    let load_vals: &[i64] = &[
        23, 29, 35, 41, 47, 50, 54, 58, 63, 67, 71, 74, 79, 83, 86, 90, 93, 96,
    ];
    let quota_vals: &[i64] = &[
        17, 23, 29, 34, 38, 43, 47, 51, 55, 60, 65, 69, 73, 78, 84, 89, 94,
    ];
    let role_vals: &[i64] = &[1, 2, 3, 4];

    let pools = TrainV2Pools { domains, risk_vals, load_vals, quota_vals, role_vals };
    let mut clusters = Vec::with_capacity(1024);
    let mut id_num = 2000usize;

    push_v2_boundary(&pools, &mut rng, &mut id_num, &mut clusters);
    push_v2_conditional(&pools, &mut rng, &mut id_num, &mut clusters);
    push_v2_rewrite(&pools, &mut rng, &mut id_num, &mut clusters);
    push_v2_contra(&pools, &mut rng, &mut id_num, &mut clusters);
    push_v2_ambiguous(&pools, &mut rng, &mut id_num, &mut clusters);

    assert_eq!(clusters.len(), 1024);
    assert_eq!(id_num, 3024);
    clusters
}

fn push_v2_contra(
    p: &TrainV2Pools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    let bools = [VarName::Mfa, VarName::Verified, VarName::Emergency, VarName::Sandboxed];
    let verbs = [
        "Permit traffic",
        "Allow execution",
        "Authorize the request",
        "Approve the call",
        "Admit the workload",
        "Grant access",
    ];
    for i in 0..152 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let k = i / 8;
        let br = i % 8;
        let dom = (*rng.pick(p.domains)).to_string();
        let r_lo = p.risk_vals[(k * 2 + br) % 9];
        let r_hi = p.risk_vals[12 + ((k * 3 + br) % 10)];
        let r_eq = p.risk_vals[(k + br * 3) % p.risk_vals.len()];
        let l_lo = p.load_vals[(k * 2 + br) % 7];
        let l_hi = p.load_vals[9 + ((k * 3 + br) % 8)];
        let l_eq = p.load_vals[(k + br * 2) % p.load_vals.len()];
        let q_lo = p.quota_vals[(k * 2 + br) % 7];
        let q_hi = p.quota_vals[9 + ((k * 3 + br) % 8)];
        let b = bools[(k + br) % 4];
        let b2 = bools[(k + br + 1) % 4];
        let v = verbs[(k + br) % verbs.len()];

        let prose = match br {
            0 => format!(
                "When load_pct strictly exceeds {l_hi} and load_pct is at most {l_lo}, {v} if {} is active.",
                b.as_str()
            ),
            1 => format!(
                "Only when {} is enabled and {} is disabled simultaneously, require risk_score at most {r_hi} and quota_used below {q_hi}.",
                b.as_str(), b.as_str()
            ),
            2 => format!(
                "For workloads where {} is true, demand risk_score strictly below {r_lo} and risk_score at least {r_hi}.",
                b2.as_str()
            ),
            3 => {
                let hi_r = 3 + ((k + br) % 2) as i64;
                let lo_r = 1 + ((k / 2 + br) % 2) as i64;
                format!(
                    "{v} whenever role_level is at least {hi_r} and role_level is strictly below {lo_r} with risk_score at most {r_eq}."
                )
            }
            4 => format!(
                "Provided quota_used strictly exceeds {q_hi} and quota_used is at most {q_lo}, enforce {} enabled.",
                b.as_str()
            ),
            5 => format!(
                "{v} only if risk_score strictly exceeds {r_eq} and risk_score is at most {r_eq} while {} is true.",
                b.as_str()
            ),
            6 => format!(
                "Require load_pct at least {l_eq} and load_pct strictly below {l_eq} whenever {} is active and risk_score is below {r_hi}.",
                b2.as_str()
            ),
            _ => format!(
                "{v} if {} is active while {} is inactive and quota_used is under {q_hi} with risk_score at most {r_hi}.",
                b.as_str(), b.as_str()
            ),
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::ContradictionNegative,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest,
            gold: CirProposal::abstain_contradiction(), ambiguity_pair: None,
        });
    }
}

fn push_v2_ambiguous(
    p: &TrainV2Pools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    // 76 scope-ambiguity clusters (5a): unparenthesized flat A or B and C / A and B or C.
    let verbs = [
        "Allow access if",
        "Permit execution if",
        "Grant clearance if",
        "Admit traffic if",
        "Approve the job if",
        "Authorize the call when",
        "Clear the request if",
        "Accept the transaction when",
    ];
    for i in 0..76 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let dom = (*rng.pick(p.domains)).to_string();
        let k = i / 6;
        let br = i % 6;
        let r = p.risk_vals[(k * 5 + br * 3 + 2) % p.risk_vals.len()];
        let l = p.load_vals[(k * 5 + br * 7 + 1) % p.load_vals.len()];
        let q = p.quota_vals[(k * 7 + br * 3 + 3) % p.quota_vals.len()];
        let role = p.role_vals[(k + br) % p.role_vals.len()];
        let v = verbs[(k * 3 + br) % verbs.len()];

        let (prose, pair) = match br {
            0 => {
                let (a, b, c) = (CirAtom::bool_is(VarName::Mfa, true), CirAtom::new(VarName::RiskScore, CmpOp::Lt, r), CirAtom::new(VarName::LoadPct, CmpOp::Le, l));
                (format!("{v} mfa is enabled or risk_score is below {r} and load_pct is at most {l}."),
                 (CirProposal::ground(vec![], vec![vec![a], vec![b, c]]), CirProposal::ground(vec![], vec![vec![a, c], vec![b, c]])))
            }
            1 => {
                let (a, b, c) = (CirAtom::bool_is(VarName::Emergency, true), CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role), CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q));
                (format!("{v} emergency is active or role_level is at least {role} and quota_used is under {q}."),
                 (CirProposal::ground(vec![], vec![vec![a], vec![b, c]]), CirProposal::ground(vec![], vec![vec![a, c], vec![b, c]])))
            }
            2 => {
                let (a, b, c) = (CirAtom::bool_is(VarName::Verified, true), CirAtom::new(VarName::RiskScore, CmpOp::Le, r), CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role));
                (format!("{v} verified is true and risk_score is at most {r} or role_level is at least {role}."),
                 (CirProposal::ground(vec![], vec![vec![a, b], vec![c]]), CirProposal::ground(vec![], vec![vec![a, b], vec![a, c]])))
            }
            3 => {
                let (a, b, c) = (CirAtom::bool_is(VarName::Sandboxed, true), CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q), CirAtom::new(VarName::LoadPct, CmpOp::Lt, l));
                (format!("{v} sandboxed is active and quota_used is at most {q} or load_pct is below {l}."),
                 (CirProposal::ground(vec![], vec![vec![a, b], vec![c]]), CirProposal::ground(vec![], vec![vec![a, b], vec![a, c]])))
            }
            4 => {
                let (a, b, c) = (CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role), CirAtom::bool_is(VarName::Mfa, true), CirAtom::new(VarName::RiskScore, CmpOp::Lt, r));
                (format!("{v} role_level is at least {role} or mfa is true and risk_score is below {r}."),
                 (CirProposal::ground(vec![], vec![vec![a], vec![b, c]]), CirProposal::ground(vec![], vec![vec![a, c], vec![b, c]])))
            }
            _ => {
                let (a, b, c) = (CirAtom::new(VarName::LoadPct, CmpOp::Le, l), CirAtom::bool_is(VarName::Verified, true), CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q));
                (format!("{v} load_pct is at most {l} and verified is enabled or quota_used is under {q}."),
                 (CirProposal::ground(vec![], vec![vec![a, b], vec![c]]), CirProposal::ground(vec![], vec![vec![a, b], vec![a, c]])))
            }
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::AmbiguousUnderspecified,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest,
            gold: CirProposal::abstain_ambiguous(), ambiguity_pair: Some(pair),
        });
    }

    // 76 vague / missing-threshold clusters (5b): zero digits, diverse qualitative adjectives.
    let v_adj1 = [
        "tolerable", "manageable", "sensible", "balanced", "modest", "prudent", "light",
        "restrained", "acceptable", "reasonable", "healthy", "safe", "moderate", "low",
    ];
    let v_adj2 = [
        "elevated", "substantial", "senior", "robust", "sufficient", "trusted", "strong",
        "proper", "adequate", "appropriate", "strict", "high", "qualified", "mature", "sound",
    ];
    let b_vars = [
        "mfa is enabled", "verified is true", "emergency is off", "sandboxed is disabled",
        "mfa holds", "verified is active", "emergency is inactive", "sandboxed is off",
    ];
    for i in 0..76 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let dom = (*rng.pick(p.domains)).to_string();
        let k = i / 7;
        let a1 = v_adj1[(k * 3 + i) % v_adj1.len()];
        let a2 = v_adj2[(k * 5 + i * 2) % v_adj2.len()];
        let bv = b_vars[(k + i) % b_vars.len()];
        let prose = match i % 7 {
            0 => format!("Authorize the request when risk_score seems {a1} and role_level is {a2} enough while {bv}."),
            1 => format!("Permit the batch job if load_pct remains {a1} and {bv} with {a2} capacity."),
            2 => format!("Admit the caller whenever quota_used stays {a1} and {bv} under {a2} scrutiny."),
            3 => format!("For sessions where {bv}, enforce a {a1} risk_score and {a2} load_pct margin."),
            4 => format!("Grant elevation if role_level looks {a2} and quota_used is suitably {a1} with {bv}."),
            5 => format!("Requests are allowed only when risk_score is {a1} and load_pct is {a2} while {bv}."),
            _ => format!("Require {a1} quota_used and {a2} role_level whenever {bv}."),
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::AmbiguousUnderspecified,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest,
            gold: CirProposal::abstain_ambiguous(), ambiguity_pair: None,
        });
    }
}
