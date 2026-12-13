//! Strictly disjoint `Split::Train` control strata (Strata 4–5: 80 contradiction + 80 ambiguous = 160 clusters)
//! and top-level `generate_train()` assembly (`N = 512`, IDs `train-1000..train-1511`).

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::train::{TrainPools, push_train_boundary, push_train_conditional, push_train_rewrite};
use super::{BenchmarkCluster, Rng, Split, Stratum, spec_digest};

pub(super) fn generate_train() -> Vec<BenchmarkCluster> {
    let mut rng = Rng::new(0x5837_77A1_0003_F17E);
    let domains: &[&str] = &[
        "Edge Compute Policy",
        "Billing Guard Policy",
        "Database Replica Gate",
        "Service Mesh Rule",
        "Batch Pipeline Policy",
        "Audit Vault Control",
        "Deployment Rollout Gate",
        "Queue Admission Rule",
    ];
    // Strictly disjoint from dev ({18,24,30,36,42,48,54,62}) and confirm ({15,21,27,33,39,45,51,59}).
    let risk_vals: &[i64] = &[11, 13, 17, 19, 22, 25, 28, 31, 34, 37, 40, 43, 46, 49, 53, 56, 60, 64, 68, 73, 77, 81];
    // Strictly disjoint from dev ({55,64,72,78,84,88}) and confirm ({52,61,69,76,82,91}).
    let load_vals: &[i64] = &[23, 29, 35, 41, 47, 50, 54, 58, 63, 67, 71, 74, 79, 83, 86, 90, 93];
    // Strictly disjoint from dev ({45,58,66,74,82}) and confirm ({41,53,63,71,86}).
    let quota_vals: &[i64] = &[17, 23, 29, 34, 38, 43, 47, 51, 55, 60, 65, 69, 73, 78, 84, 89, 94];
    let role_vals: &[i64] = &[1, 2, 3, 4];

    let pools = TrainPools { domains, risk_vals, load_vals, quota_vals, role_vals };
    let mut clusters = Vec::with_capacity(512);
    let mut id_num = 1000usize;

    push_train_boundary(&pools, &mut rng, &mut id_num, &mut clusters);
    push_train_conditional(&pools, &mut rng, &mut id_num, &mut clusters);
    push_train_rewrite(&pools, &mut rng, &mut id_num, &mut clusters);
    push_train_contra(&pools, &mut rng, &mut id_num, &mut clusters);
    push_train_ambiguous(&pools, &mut rng, &mut id_num, &mut clusters);

    assert_eq!(clusters.len(), 512);
    assert_eq!(id_num, 1512);
    clusters
}

fn push_train_contra(
    p: &TrainPools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    let bools = [VarName::Mfa, VarName::Verified, VarName::Emergency, VarName::Sandboxed];
    for i in 0..80 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let k = i / 5;
        let dom = (*rng.pick(p.domains)).to_string();
        let r_lo = p.risk_vals[k % 9];
        let r_hi = p.risk_vals[12 + (k % 10)];
        let l_lo = p.load_vals[k % 7];
        let l_hi = p.load_vals[9 + (k % 8)];
        let q_lo = p.quota_vals[k % 7];
        let q_hi = p.quota_vals[9 + (k % 8)];
        let b = bools[k % 4];
        let b2 = bools[(k + 1) % 4];

        let prose = match i % 5 {
            0 => format!(
                "When load_pct strictly exceeds {l_hi} and load_pct is at most {l_lo}, permit traffic if {} is active.",
                b.as_str()
            ),
            1 => format!(
                "Only when {} is enabled and {} is disabled simultaneously, require risk_score at most {r_hi} and quota_used below {q_hi}.",
                b.as_str(),
                b.as_str()
            ),
            2 => format!(
                "For workloads where {} is true, demand risk_score strictly below {r_lo} and risk_score at least {r_hi}.",
                b2.as_str()
            ),
            3 => {
                let hi_r = 3 + (k % 2) as i64;
                let lo_r = 1 + (k % 2) as i64;
                format!(
                    "Authorize execution whenever role_level is at least {hi_r} and role_level is strictly below {lo_r} with risk_score at most {r_lo}."
                )
            }
            _ => format!(
                "Provided quota_used strictly exceeds {q_hi} and quota_used is at most {q_lo}, enforce {} enabled.",
                b.as_str()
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

fn push_train_ambiguous(
    p: &TrainPools<'_>,
    rng: &mut Rng,
    id_num: &mut usize,
    clusters: &mut Vec<BenchmarkCluster>,
) {
    // 40 scope-ambiguity clusters (5a): unparenthesized `A or B and C` / `A and B or C`
    // with concrete separating witness pairs and zero disambiguators.
    let verbs = ["Allow access if", "Permit execution if", "Grant clearance if", "Admit traffic if", "Approve the job if"];
    for i in 0..40 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let dom = (*rng.pick(p.domains)).to_string();
        let r = p.risk_vals[(i * 3 + 2) % p.risk_vals.len()];
        let l = p.load_vals[(i * 5 + 1) % p.load_vals.len()];
        let q = p.quota_vals[(i * 7 + 3) % p.quota_vals.len()];
        let role = p.role_vals[i % p.role_vals.len()];
        let v = verbs[i % verbs.len()];

        let (prose, pair) = match i % 4 {
            0 => {
                let a = CirAtom::bool_is(VarName::Mfa, true);
                let b = CirAtom::new(VarName::RiskScore, CmpOp::Lt, r);
                let c = CirAtom::new(VarName::LoadPct, CmpOp::Le, l);
                (
                    format!("{v} mfa is enabled or risk_score is below {r} and load_pct is at most {l}."),
                    (CirProposal::ground(vec![], vec![vec![a], vec![b, c]]), CirProposal::ground(vec![], vec![vec![a, c], vec![b, c]])),
                )
            }
            1 => {
                let a = CirAtom::bool_is(VarName::Emergency, true);
                let b = CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role);
                let c = CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q);
                (
                    format!("{v} emergency is active or role_level is at least {role} and quota_used is under {q}."),
                    (CirProposal::ground(vec![], vec![vec![a], vec![b, c]]), CirProposal::ground(vec![], vec![vec![a, c], vec![b, c]])),
                )
            }
            2 => {
                let a = CirAtom::bool_is(VarName::Verified, true);
                let b = CirAtom::new(VarName::RiskScore, CmpOp::Le, r);
                let c = CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role);
                (
                    format!("{v} verified is true and risk_score is at most {r} or role_level is at least {role}."),
                    (CirProposal::ground(vec![], vec![vec![a, b], vec![c]]), CirProposal::ground(vec![], vec![vec![a, b], vec![a, c]])),
                )
            }
            _ => {
                let a = CirAtom::bool_is(VarName::Sandboxed, true);
                let b = CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q);
                let c = CirAtom::new(VarName::LoadPct, CmpOp::Lt, l);
                (
                    format!("{v} sandboxed is active and quota_used is at most {q} or load_pct is below {l}."),
                    (CirProposal::ground(vec![], vec![vec![a, b], vec![c]]), CirProposal::ground(vec![], vec![vec![a, b], vec![a, c]])),
                )
            }
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::AmbiguousUnderspecified,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest,
            gold: CirProposal::abstain_ambiguous(), ambiguity_pair: Some(pair),
        });
    }

    // 40 vague / missing-threshold clusters (5b): zero digits, distinct vague adjectives + observables.
    let v_adj1 = ["tolerable", "manageable", "sensible", "balanced", "modest", "prudent", "light", "restrained"];
    let v_adj2 = ["elevated", "substantial", "senior", "robust", "sufficient", "trusted", "strong", "proper"];
    let b_vars = ["mfa is enabled", "verified is true", "emergency is off", "sandboxed is disabled", "mfa holds"];
    for i in 0..40 {
        let cid = format!("train-{}", *id_num);
        *id_num += 1;
        let dom = (*rng.pick(p.domains)).to_string();
        let a1 = v_adj1[i % v_adj1.len()];
        let a2 = v_adj2[(i / 5) % v_adj2.len()];
        let bv = b_vars[i % b_vars.len()];
        let prose = match i % 5 {
            0 => format!("Authorize the request when risk_score seems {a1} and role_level is {a2} enough while {bv}."),
            1 => format!("Permit the batch job if load_pct remains {a1} and {bv} with {a2} capacity."),
            2 => format!("Admit the caller whenever quota_used stays {a1} and {bv} under {a2} scrutiny."),
            3 => format!("For sessions where {bv}, enforce a {a1} risk_score and {a2} load_pct margin."),
            _ => format!("Grant elevation if role_level looks {a2} and quota_used is suitably {a1} with {bv}."),
        };
        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid, split: Split::Train, stratum: Stratum::AmbiguousUnderspecified,
            domain_context: dom, source_prose: prose, spec_frame_digest: digest,
            gold: CirProposal::abstain_ambiguous(), ambiguity_pair: None,
        });
    }
}
