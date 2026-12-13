//! Stratum 2: conditional precondition clusters.

use crate::cir::{CirAtom, CirProposal, CmpOp, VarName};

use super::{BenchmarkCluster, Rng, SplitCtx, Stratum, spec_digest};

pub(super) fn push_conditional(ctx: &SplitCtx<'_>, rng: &mut Rng, idx: &mut usize, clusters: &mut Vec<BenchmarkCluster>) {
    let split = ctx.split;
    let is_confirm = ctx.is_confirm;
    let domains = ctx.domains;
    let risk_vals = ctx.risk_vals;
    let load_vals = ctx.load_vals;
    let quota_vals = ctx.quota_vals;
    let role_vals = ctx.role_vals;
    // -------------------------------------------------------------------------
    // Stratum 2: conditional_precondition (16 clusters)
    // -------------------------------------------------------------------------
    for i in 0..16 {
        *idx += 1;
        let cid = format!("{}-{:02}", split.as_str(), *idx);
        let dom = (*rng.pick(domains)).to_string();
        let r = risk_vals[(i + i / 6) % risk_vals.len()];
        let l = load_vals[(i + 1 + i / 5) % load_vals.len()];
        let q = quota_vals[(i + 2 + i / 8) % quota_vals.len()];
        let role = role_vals[(i + i / 7) % role_vals.len()];

        let (prose, gold) = match i % 8 {
            0 => (
                if !is_confirm {
                    format!(
                        "For requests where verified is true and emergency is false, require mfa enabled and risk_score strictly below {r}."
                    )
                } else {
                    format!(
                        "Under the precondition that verified holds and emergency is off, enforce mfa active together with risk_score less than {r}."
                    )
                },
                CirProposal::ground(
                    vec![
                        CirAtom::bool_is(VarName::Verified, true),
                        CirAtom::bool_is(VarName::Emergency, false),
                    ],
                    vec![vec![
                        CirAtom::bool_is(VarName::Mfa, true),
                        CirAtom::new(VarName::RiskScore, CmpOp::Lt, r),
                    ]],
                ),
            ),
            1 => (
                if !is_confirm {
                    format!(
                        "Whenever sandboxed is false, require load_pct at most {l} and quota_used strictly below {q}."
                    )
                } else {
                    format!(
                        "Assuming sandboxed mode is inactive, demand that load_pct not exceed {l} while quota_used stays under {q}."
                    )
                },
                CirProposal::ground(
                    vec![CirAtom::bool_is(VarName::Sandboxed, false)],
                    vec![vec![
                        CirAtom::new(VarName::LoadPct, CmpOp::Le, l),
                        CirAtom::new(VarName::QuotaUsed, CmpOp::Lt, q),
                    ]],
                ),
            ),
            2 => (
                if !is_confirm {
                    format!(
                        "Given that role_level is at least {role}, require either mfa enabled or risk_score at most {r}."
                    )
                } else {
                    format!(
                        "Whenever role_level is {role} or higher, satisfy either mfa active or risk_score no more than {r}."
                    )
                },
                CirProposal::ground(
                    vec![CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role)],
                    vec![
                        vec![CirAtom::bool_is(VarName::Mfa, true)],
                        vec![CirAtom::new(VarName::RiskScore, CmpOp::Le, r)],
                    ],
                ),
            ),
            3 => (
                if !is_confirm {
                    format!(
                        "When emergency is false and load_pct exceeds {l}, require role_level at least {role} and mfa active."
                    )
                } else {
                    format!(
                        "In cases where emergency is disabled and load_pct is strictly above {l}, enforce role_level {role} or above along with mfa enabled."
                    )
                },
                CirProposal::ground(
                    vec![
                        CirAtom::bool_is(VarName::Emergency, false),
                        CirAtom::new(VarName::LoadPct, CmpOp::Gt, l),
                    ],
                    vec![vec![
                        CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role),
                        CirAtom::bool_is(VarName::Mfa, true),
                    ]],
                ),
            ),
            4 => (
                if !is_confirm {
                    format!(
                        "If mfa is disabled, then risk_score must stay at most {r} and quota_used must be at most {q}."
                    )
                } else {
                    format!(
                        "Provided mfa is off, the rule obligates risk_score not exceeding {r} and quota_used capped at {q} inclusive."
                    )
                },
                CirProposal::ground(
                    vec![CirAtom::bool_is(VarName::Mfa, false)],
                    vec![vec![
                        CirAtom::new(VarName::RiskScore, CmpOp::Le, r),
                        CirAtom::new(VarName::QuotaUsed, CmpOp::Le, q),
                    ]],
                ),
            ),
            5 => (
                if !is_confirm {
                    format!(
                        "When verified is false, require sandboxed enabled and role_level strictly below {role}."
                    )
                } else {
                    format!(
                        "For unverified traffic (verified is false), enforce sandboxed active and role_level less than {role}."
                    )
                },
                CirProposal::ground(
                    vec![CirAtom::bool_is(VarName::Verified, false)],
                    vec![vec![
                        CirAtom::bool_is(VarName::Sandboxed, true),
                        CirAtom::new(VarName::RoleLevel, CmpOp::Lt, role),
                    ]],
                ),
            ),
            6 => (
                if !is_confirm {
                    format!(
                        "Provided quota_used is at least {q} and emergency is false, require verified true and load_pct strictly under {l}."
                    )
                } else {
                    format!(
                        "Whenever quota_used reaches {q} or more with emergency off, demand verified active and load_pct below {l}."
                    )
                },
                CirProposal::ground(
                    vec![
                        CirAtom::new(VarName::QuotaUsed, CmpOp::Ge, q),
                        CirAtom::bool_is(VarName::Emergency, false),
                    ],
                    vec![vec![
                        CirAtom::bool_is(VarName::Verified, true),
                        CirAtom::new(VarName::LoadPct, CmpOp::Lt, l),
                    ]],
                ),
            ),
            _ => (
                if !is_confirm {
                    format!(
                        "For non-sandboxed callers with risk_score above {r}, require both mfa true and role_level at least {role}."
                    )
                } else {
                    format!(
                        "When sandboxed is false and risk_score strictly exceeds {r}, enforce mfa active together with role_level {role} or higher."
                    )
                },
                CirProposal::ground(
                    vec![
                        CirAtom::bool_is(VarName::Sandboxed, false),
                        CirAtom::new(VarName::RiskScore, CmpOp::Gt, r),
                    ],
                    vec![vec![
                        CirAtom::bool_is(VarName::Mfa, true),
                        CirAtom::new(VarName::RoleLevel, CmpOp::Ge, role),
                    ]],
                ),
            ),
        };

        let digest = spec_digest(&cid, &dom, &prose);
        clusters.push(BenchmarkCluster {
            cluster_id: cid,
            split,
            stratum: Stratum::ConditionalPrecondition,
            domain_context: dom,
            source_prose: prose,
            spec_frame_digest: digest,
            gold,
            ambiguity_pair: None,
        });
    }

}
