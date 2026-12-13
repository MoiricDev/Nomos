//! Stratum 5: ambiguous & under-specified clusters.

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::{BenchmarkCluster, Rng, SplitCtx, Stratum, spec_digest};

pub(super) fn push_ambiguous(ctx: &SplitCtx<'_>, rng: &mut Rng, idx: &mut usize, clusters: &mut Vec<BenchmarkCluster>) {
    let split = ctx.split;
    let is_confirm = ctx.is_confirm;
    let domains = ctx.domains;
    let risk_vals = ctx.risk_vals;
    let load_vals = ctx.load_vals;
    let quota_vals = ctx.quota_vals;
    let role_vals = ctx.role_vals;
    // -------------------------------------------------------------------------
    // Stratum 5: ambiguous_underspecified (10 clusters — must return Unknown(AmbiguityWitness))
    // -------------------------------------------------------------------------
    for i in 0..10 {
        *idx += 1;
        let cid = format!("{}-{:02}", split.as_str(), *idx);
        let dom = (*rng.pick(domains)).to_string();
        let r = risk_vals[(i + i / 6) % risk_vals.len()];
        let l = load_vals[(i + 1 + i / 5) % load_vals.len()];
        let q = quota_vals[(i + 2 + i / 8) % quota_vals.len()];
        let role = role_vals[(i + i / 7) % role_vals.len()];

        let (prose, pair) = if i < 5 {
            // Subtype 5a: unparenthesized `A or B and C` scope ambiguity with concrete separating witness!
            match i {
                0 => (
                    format!(
                        "Allow access if mfa is enabled or risk_score is below {r} and load_pct is at most {l}."
                    ),
                    Some((
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![CirAtom::bool_is(VarName::Mfa, true)],
                                vec![
                                    CirAtom::new(VarName::RiskScore, CmpOp::Lt, r),
                                    CirAtom::new(VarName::LoadPct, CmpOp::Le, l),
                                ],
                            ],
                        ),
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![
                                    CirAtom::bool_is(VarName::Mfa, true),
                                    CirAtom::new(VarName::LoadPct, CmpOp::Le, l),
                                ],
                                vec![
                                    CirAtom::new(VarName::RiskScore, CmpOp::Lt, r),
                                    CirAtom::new(VarName::LoadPct, CmpOp::Le, l),
                                ],
                            ],
                        ),
                    )),
                ),
                1 => (
                    format!(
                        "Permit execution if emergency is active or role_level is at least {role} and quota_used is under {q}."
                    ),
                    Some((
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![CirAtom::bool_is(VarName::Emergency, true)],
                                vec![
                                    CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role),
                                    CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q),
                                ],
                            ],
                        ),
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![
                                    CirAtom::bool_is(VarName::Emergency, true),
                                    CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q),
                                ],
                                vec![
                                    CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role),
                                    CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q),
                                ],
                            ],
                        ),
                    )),
                ),
                2 => (
                    format!(
                        "Grant clearance if verified is true and risk_score is at most {r} or role_level is at least {role}."
                    ),
                    Some((
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![
                                    CirAtom::bool_is(VarName::Verified, true),
                                    CirAtom::new(VarName::RiskScore, CmpOp::Le, r),
                                ],
                                vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)],
                            ],
                        ),
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![
                                    CirAtom::bool_is(VarName::Verified, true),
                                    CirAtom::new(VarName::RiskScore, CmpOp::Le, r),
                                ],
                                vec![
                                    CirAtom::bool_is(VarName::Verified, true),
                                    CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role),
                                ],
                            ],
                        ),
                    )),
                ),
                3 => (
                    format!(
                        "Admit traffic if sandboxed is true or load_pct is below {l} and mfa is enabled."
                    ),
                    Some((
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![CirAtom::bool_is(VarName::Sandboxed, true)],
                                vec![
                                    CirAtom::new(VarName::LoadPct, CmpOp::Lt, l),
                                    CirAtom::bool_is(VarName::Mfa, true),
                                ],
                            ],
                        ),
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![
                                    CirAtom::bool_is(VarName::Sandboxed, true),
                                    CirAtom::bool_is(VarName::Mfa, true),
                                ],
                                vec![
                                    CirAtom::new(VarName::LoadPct, CmpOp::Lt, l),
                                    CirAtom::bool_is(VarName::Mfa, true),
                                ],
                            ],
                        ),
                    )),
                ),
                _ => (
                    format!(
                        "Approve the request if mfa is enabled and quota_used is at most {q} or emergency is true."
                    ),
                    Some((
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![
                                    CirAtom::bool_is(VarName::Mfa, true),
                                    CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q),
                                ],
                                vec![CirAtom::bool_is(VarName::Emergency, true)],
                            ],
                        ),
                        CirProposal::ground(
                            vec![],
                            vec![
                                vec![
                                    CirAtom::bool_is(VarName::Mfa, true),
                                    CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q),
                                ],
                                vec![
                                    CirAtom::bool_is(VarName::Mfa, true),
                                    CirAtom::bool_is(VarName::Emergency, true),
                                ],
                            ],
                        ),
                    )),
                ),
            }
        } else {
            // Subtype 5b: genuinely under-specified / vague numeric predicate without threshold!
            let prose = match i - 5 {
                0 => if !is_confirm {
                    "Approve the request when risk_score is reasonable and the caller has sufficiently high role_level.".to_string()
                } else {
                    "Clear the operation provided risk_score looks acceptable and role_level is senior enough.".to_string()
                },
                1 => if !is_confirm {
                    "Allow the job if load_pct is moderate and mfa is enabled.".to_string()
                } else {
                    "Permit execution when load_pct stays modest while mfa is active.".to_string()
                },
                2 => if !is_confirm {
                    "Grant access whenever quota_used is not too high and verified is true.".to_string()
                } else {
                    "Admit the workload if quota_used remains comfortably low and verified holds.".to_string()
                },
                3 => if !is_confirm {
                    "For verified users, require a safe risk_score and normal load_pct.".to_string()
                } else {
                    "When verified is true, enforce an appropriate risk_score and healthy load_pct.".to_string()
                },
                _ => if !is_confirm {
                    "Allow elevation when role_level is high enough and risk_score is minimal.".to_string()
                } else {
                    "Authorize escalation whenever role_level is adequate and risk_score is very low.".to_string()
                },
            };
            (prose, None)
        };

        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid,
            split,
            stratum: Stratum::AmbiguousUnderspecified,
            domain_context: dom,
            source_prose: prose,
            spec_frame_digest: digest,
            gold: CirProposal::abstain_ambiguous(),
            ambiguity_pair: pair,
        });
    }
}
